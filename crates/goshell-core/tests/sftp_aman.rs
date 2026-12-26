//! SFTP tidak boleh menghilangkan data: tautan simbolik, menimpa file (izin, pemilik, gagal di tengah, koneksi putus),
//! dan unduhan folder yang sebagian isinya tidak bisa disalin apa adanya.
//!
//! Servernya sistem file di memori (`tests/support/memfs.rs`). Dengan `GOSHELL_TEST_WSL=<nama distro>`, aturan yang
//! sama juga dijalankan terhadap `sftp-server` OpenSSH sungguhan di WSL.

mod support;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use goshell_core::{CoreError, SftpClient, SshTarget, TransferProgress};
use russh_sftp::protocol::StatusCode;
use support::memfs::{self, Bersama, Ganggu, MemFs};
use support::sshd::{self, Opts};

type Pemantau = Box<dyn Fn(u64) + Send + Sync>;

#[derive(Default)]
struct P {
    batal: Arc<AtomicBool>,
    /// Dipanggil setiap ada kemajuan, dengan jumlah byte yang sudah disalin.
    saat_jalan: Option<Pemantau>,
}
impl TransferProgress for P {
    fn on_progress(&self, done: u64, _total: u64, _f: String) {
        if let Some(cek) = &self.saat_jalan {
            cek(done);
        }
    }
    fn is_cancelled(&self) -> bool {
        self.batal.load(Ordering::SeqCst)
    }
}
fn p() -> Arc<P> {
    Arc::new(P::default())
}
fn sudah_batal() -> Arc<P> {
    Arc::new(P {
        batal: Arc::new(AtomicBool::new(true)),
        saat_jalan: None,
    })
}

fn dir_uji() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("goshell-sftp-aman-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: dijalankan sekali, sebelum koneksi pertama dari tes mana pun
        unsafe { std::env::set_var("GOSHELL_KNOWN_HOSTS", dir.join("known_hosts")) };
        dir
    })
}

/// Folder lokal kosong untuk satu tes.
fn lokal(nama: &str) -> PathBuf {
    let d = dir_uji().join(nama);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn tulis(dir: &std::path::Path, nama: &str, isi: &str) -> String {
    let f = dir.join(nama);
    std::fs::write(&f, isi).unwrap();
    f.to_string_lossy().into_owned()
}

fn target(port: u16) -> SshTarget {
    SshTarget {
        hostname: "127.0.0.1".into(),
        port,
        username: sshd::USER.into(),
        password: Some(sshd::PASSWORD.into()),
        private_key: None,
        passphrase: None,
        use_agent: false,
        interactive: None,
        forwarding: None,
        proxy: None,
        jump: None,
    }
}

async fn layani(opts: Opts) -> u16 {
    static KUNCI: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    dir_uji();
    let port = sshd::start(
        Opts {
            host_seed: 9,
            ..opts
        },
        0,
    )
    .await;
    let _g = KUNCI.lock().await; // known_hosts ditulis satu per satu
    match SftpClient::connect(target(port)).await {
        Err(CoreError::UnknownHostKey {
            host, port, pubkey, ..
        }) => goshell_core::known_hosts_trust(host, port, pubkey).unwrap(),
        other => panic!("harus UnknownHostKey, dapat {:?}", other.map(|_| ())),
    }
    port
}

async fn sambung(fs: MemFs) -> (Bersama, u16, Arc<SftpClient>) {
    let fs = Arc::new(Mutex::new(fs));
    let port = layani(Opts {
        mem: Some(fs.clone()),
        ..Default::default()
    })
    .await;
    let c = SftpClient::connect(target(port)).await.expect("sambung");
    (fs, port, c)
}

fn pesan<T>(r: Result<T, CoreError>) -> String {
    match r {
        Ok(_) => panic!("seharusnya gagal"),
        Err(e) => e.to_string(),
    }
}

/// Nama di folder `/kerja`.
fn isi_kerja(fs: &Bersama) -> Vec<String> {
    fs.lock()
        .unwrap()
        .semua()
        .iter()
        .filter_map(|p| p.strip_prefix("/kerja/").map(String::from))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn menghapus_tautan_tidak_menyentuh_tujuannya() {
    let mut m = MemFs::baru();
    for d in ["/data", "/data/sub", "/kerja", "/kerja/dalam"] {
        m.folder(d);
    }
    m.file("/data/penting.txt", "jangan hilang", 0o644);
    m.file("/data/sub/juga.txt", "ini juga", 0o644);
    m.tautan("/kerja/ke-data", "/data");
    m.tautan("/kerja/dalam/ke-data", "../../data");
    m.tautan("/kerja/dalam/ke-file", "/data/penting.txt");
    m.tautan("/kerja/dalam/rusak", "/tidak/ada");
    m.file("/kerja/dalam/biasa.txt", "x", 0o644);
    m.khusus("/kerja/dalam/mysql.sock", memfs::SOCK);
    let (fs, _, c) = sambung(m).await;

    c.remove("/kerja/ke-data/".into()).await.unwrap(); // garis miring di akhir pun hanya menghapus tautannya
    assert_eq!(
        isi_kerja(&fs),
        [
            "dalam",
            "dalam/biasa.txt",
            "dalam/ke-data",
            "dalam/ke-file",
            "dalam/mysql.sock",
            "dalam/rusak"
        ]
    );
    c.remove("/kerja/dalam".into()).await.unwrap(); // folder berisi tautan dan socket
    assert!(isi_kerja(&fs).is_empty());
    {
        let fs = fs.lock().unwrap();
        assert_eq!(
            fs.isi("/data/penting.txt").as_deref(),
            Some("jangan hilang")
        );
        assert_eq!(fs.isi("/data/sub/juga.txt").as_deref(), Some("ini juga"));
    }
    for bahaya in ["/", "", "/kerja/..", "/kerja/."] {
        assert!(
            matches!(
                c.remove(bahaya.into()).await,
                Err(CoreError::Invalid { .. })
            ),
            "{bahaya:?}"
        );
    }
    assert!(
        pesan(c.remove("/kerja/tidak-ada".into()).await)
            .contains("/kerja/tidak-ada: tidak ada di server")
    );
    c.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn daftar_menampilkan_tujuan_tautan() {
    let mut m = MemFs::baru();
    for d in ["/data", "/kerja"] {
        m.folder(d);
    }
    m.file("/data/besar.txt", "1234567890", 0o640);
    m.tautan("/kerja/A-folder", "/data");
    m.tautan("/kerja/file", "/data/besar.txt");
    m.tautan("/kerja/rusak", "/tidak/ada");
    m.tautan("/kerja/putar", "putar");
    m.khusus("/kerja/sock", memfs::SOCK);
    m.folder("/kerja/z");
    let (_, _, c) = sambung(m).await;
    let d = c.list("/kerja".into()).await.unwrap();
    let ringkas: Vec<_> = d
        .iter()
        .map(|e| (e.name.as_str(), e.is_dir, e.is_symlink))
        .collect();
    assert_eq!(
        ringkas,
        [
            ("A-folder", true, true),
            ("z", true, false),
            ("file", false, true),
            ("putar", false, true),
            ("rusak", false, true),
            ("sock", false, false)
        ]
    );
    let file = d.iter().find(|e| e.name == "file").unwrap();
    assert_eq!(
        (file.size, file.permissions),
        (10, 0o640),
        "ukuran dan izin file tujuannya"
    );
    c.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn menimpa_file_mempertahankan_izin_pemilik_dan_tautan() {
    let dir = lokal("timpa");
    // (posix-rename didukung, rename biasa menimpa)
    for (posix, menimpa) in [(true, false), (false, false), (false, true)] {
        let mut m = MemFs::baru();
        (m.posix_rename, m.rename_menimpa) = (posix, menimpa);
        for d in ["/data", "/kerja"] {
            m.folder(d);
        }
        m.file("/kerja/a.conf", "lama", 0o640);
        m.milik("/kerja/a.conf", 33, 33);
        m.file("/data/asli.txt", "lama", 0o4755);
        m.tautan("/kerja/tautan.txt", "../data/asli.txt");
        m.tautan("/kerja/belum-ada.txt", "/data/baru.txt");
        let (fs, _, c) = sambung(m).await;
        for nama in ["a.conf", "tautan.txt", "belum-ada.txt", "baru.txt"] {
            c.upload(
                tulis(&dir, nama, &format!("isi {nama}")),
                "/kerja".into(),
                p(),
            )
            .await
            .unwrap();
        }
        // Nama yang hampir sepanjang batas server tetap bisa diunggah dan ditimpa
        let panjang = "p".repeat(250);
        for isi in ["satu", "dua"] {
            c.upload_as(
                tulis(&dir, "pendek.txt", isi),
                format!("/kerja/{panjang}"),
                p(),
            )
            .await
            .unwrap();
        }
        let fs = fs.lock().unwrap();
        let ket = format!("posix={posix} menimpa={menimpa}");
        assert_eq!(
            fs.isi("/kerja/a.conf").as_deref(),
            Some("isi a.conf"),
            "{ket}"
        );
        assert_eq!(fs.hak("/kerja/a.conf"), (0o640, 33, 33), "{ket}");
        assert_eq!(
            fs.isi("/data/asli.txt").as_deref(),
            Some("isi tautan.txt"),
            "{ket}: file tujuan yang berubah"
        );
        assert_eq!(fs.hak("/data/asli.txt").0, 0o4755, "{ket}");
        assert_eq!(
            fs.isi("/data/baru.txt").as_deref(),
            Some("isi belum-ada.txt"),
            "{ket}"
        );
        assert_eq!(
            fs.hak("/kerja/baru.txt").0,
            0o644,
            "{ket}: file baru ikut umask server"
        );
        assert_eq!(
            fs.isi(&format!("/kerja/{panjang}")).as_deref(),
            Some("dua"),
            "{ket}"
        );
        let semua = fs.semua();
        assert!(
            matches!(&fs.node["/kerja/tautan.txt"].isi, memfs::Isi::Tautan(t) if t == "../data/asli.txt"),
            "{ket}: tautannya tetap ada"
        );
        assert!(
            !semua.iter().any(|n| n.contains("goshell")),
            "{ket}: tidak ada sisa file sementara: {semua:?}"
        );
        assert_eq!(
            fs.catatan.iter().any(|c| c.starts_with("tukar")),
            posix,
            "{ket}"
        );
        // Dengan posix-rename, file lama tidak pernah disisihkan
        assert_eq!(
            fs.catatan.iter().any(|c| c.contains("goshell-lama")),
            !posix && !menimpa,
            "{ket}: {:?}",
            fs.catatan
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn penggantian_yang_gagal_tidak_menghilangkan_file() {
    let dir = lokal("gagal");
    let baru = tulis(&dir, "a.txt", "baru");
    let siap = |ganggu: Vec<Ganggu>| {
        let mut m = MemFs::baru();
        m.posix_rename = false;
        m.folder("/kerja");
        m.file("/kerja/a.txt", "lama", 0o600);
        m.ganggu = ganggu;
        sambung(m)
    };
    let gagal = |path, lewati, jawab| Ganggu {
        op: "rename",
        path,
        lewati,
        jawab,
    };
    let (masuk, sisih, pulih) = ("goshell-part → ", "→ /kerja/a.txt.", "goshell-lama → ");

    // Isi baru gagal dipasang → file lama dikembalikan. (Percobaan pertama memang selalu ditolak: tujuannya masih ada.)
    let (fs, _, c) = siap(vec![gagal(masuk, 1, Some(StatusCode::Failure))]).await;
    assert!(
        pesan(c.upload(baru.clone(), "/kerja".into(), p()).await)
            .contains("/kerja/a.txt: ditolak server")
    );
    assert_eq!(isi_kerja(&fs), ["a.txt"]);
    assert_eq!(
        fs.lock().unwrap().isi("/kerja/a.txt").as_deref(),
        Some("lama")
    );

    // File lama tidak bisa disisihkan → tidak ada yang berubah
    let (fs, _, c) = siap(vec![gagal(sisih, 0, Some(StatusCode::PermissionDenied))]).await;
    assert!(
        pesan(c.upload(baru.clone(), "/kerja".into(), p()).await).contains("akses ditolak server")
    );
    assert_eq!(isi_kerja(&fs), ["a.txt"]);

    // Dipasang gagal dan dikembalikan pun gagal → keduanya masih ada dan namanya disebutkan
    let (fs, port, c) = siap(vec![
        gagal(masuk, 1, Some(StatusCode::Failure)),
        gagal(pulih, 0, Some(StatusCode::Failure)),
    ])
    .await;
    let teks = pesan(c.upload(baru.clone(), "/kerja".into(), p()).await);
    let cek_keduanya = |fs: &Bersama, teks: &str| {
        let sisa = isi_kerja(fs);
        let (lama, isi_baru) = (
            sisa.iter().find(|n| n.ends_with(".goshell-lama")).unwrap(),
            sisa.iter().find(|n| n.ends_with(".goshell-part")).unwrap(),
        );
        assert_eq!(sisa.len(), 2, "{sisa:?}");
        assert!(
            teks.contains(lama.as_str()) && teks.contains(isi_baru.as_str()),
            "{teks}"
        );
        let fs = fs.lock().unwrap();
        assert_eq!(fs.isi(&format!("/kerja/{lama}")).as_deref(), Some("lama"));
        assert_eq!(
            fs.isi(&format!("/kerja/{isi_baru}")).as_deref(),
            Some("baru")
        );
    };
    cek_keduanya(&fs, &teks);
    // … dan upload berikutnya tidak ikut membuangnya
    c.upload(tulis(&dir, "lain.txt", "x"), "/".into(), p())
        .await
        .unwrap();
    cek_keduanya(&fs, &teks);
    drop((c, port));

    // Koneksi putus tepat setelah file lama disisihkan
    let (fs, port, c) = siap(vec![gagal(sisih, 0, None)]).await;
    let teks = pesan(c.upload(baru.clone(), "/kerja".into(), p()).await);
    cek_keduanya(&fs, &teks);
    let c = {
        c.close().await;
        SftpClient::connect(target(port)).await.unwrap()
    };
    c.upload(tulis(&dir, "lain.txt", "x"), "/".into(), p())
        .await
        .unwrap();
    cek_keduanya(&fs, &teks);
    c.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn koneksi_putus_saat_mengunggah() {
    let dir = lokal("putus");
    let mut m = MemFs::baru();
    m.folder("/kerja");
    m.file("/kerja/a.txt", "lama", 0o600);
    m.ganggu = vec![Ganggu {
        op: "tulis",
        path: "",
        lewati: 3,
        jawab: None,
    }];
    let (fs, port, c) = sambung(m).await;
    let besar = tulis(&dir, "a.txt", &"b".repeat(1 << 20));
    assert!(matches!(
        c.upload(besar.clone(), "/kerja".into(), p()).await,
        Err(CoreError::Ssh { .. })
    ));
    assert_eq!(
        fs.lock().unwrap().isi("/kerja/a.txt").as_deref(),
        Some("lama"),
        "file lama utuh"
    );
    assert_eq!(
        isi_kerja(&fs).len(),
        2,
        "file sementaranya tertinggal: {:?}",
        isi_kerja(&fs)
    );

    // Tersambung lagi: unggah ulang berhasil dan sisa file sementaranya ikut dibersihkan
    let c = SftpClient::connect(target(port)).await.unwrap();
    c.upload(besar, "/kerja".into(), p()).await.unwrap();
    assert_eq!(isi_kerja(&fs), ["a.txt"]);
    assert_eq!(
        fs.lock().unwrap().isi("/kerja/a.txt").unwrap().len(),
        1 << 20
    );

    // Penukaran sempat terlaksana tetapi jawabannya hilang: dihitung berhasil, dan yang berikutnya tetap bisa
    fs.lock().unwrap().ganggu = vec![Ganggu {
        op: "tukar",
        path: "",
        lewati: 0,
        jawab: None,
    }];
    for isi in ["dua", "tiga"] {
        c.upload(tulis(&dir, "a.txt", isi), "/kerja".into(), p())
            .await
            .unwrap();
        assert_eq!(
            (
                isi_kerja(&fs),
                fs.lock().unwrap().isi("/kerja/a.txt").as_deref()
            ),
            (vec!["a.txt".to_string()], Some(isi))
        );
    }
    c.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pengguna_biasa_menimpa_file_milik_orang_lain() {
    let dir = lokal("pemilik");
    let mut m = MemFs::baru();
    (m.uid, m.grup) = (1000, vec![1000, 33]);
    m.folder("/kerja");
    for (nama, uid, gid, mode) in [
        ("grup.txt", 33, 33, 0o664),
        ("root.txt", 0, 0, 0o644),
        ("punya-sendiri.txt", 1000, 33, 0o640),
    ] {
        m.file(
            &format!("/kerja/{nama}"),
            "isi lama yang lebih panjang",
            mode,
        );
        m.milik(&format!("/kerja/{nama}"), uid, gid);
    }
    // Folder milik root yang berisi file milik sendiri (mis. /etc/nginx/sites-available)
    m.folder("/etc");
    m.milik("/etc", 0, 0);
    m.file("/etc/situs.conf", "lama", 0o644);
    m.file("/etc/rahasia.conf", "lama", 0o644);
    m.milik("/etc/rahasia.conf", 0, 0);
    let (fs, _, c) = sambung(m).await;
    for nama in ["grup.txt", "root.txt", "punya-sendiri.txt"] {
        c.upload(tulis(&dir, nama, "baru"), "/kerja".into(), p())
            .await
            .unwrap();
    }
    c.upload(tulis(&dir, "situs.conf", "baru"), "/etc".into(), p())
        .await
        .unwrap();
    assert!(
        pesan(
            c.upload(tulis(&dir, "rahasia.conf", "baru"), "/etc".into(), p())
                .await
        )
        .contains("/etc/rahasia.conf: akses ditolak server")
    );
    assert!(
        pesan(
            c.upload(tulis(&dir, "tambah.conf", "baru"), "/etc".into(), p())
                .await
        )
        .contains("akses ditolak server")
    );
    assert!(
        pesan(
            c.upload(tulis(&dir, "tambah.conf", "baru"), "/tidak-ada".into(), p())
                .await
        )
        .contains("folder tujuannya tidak ada")
    );
    {
        let fs = fs.lock().unwrap();
        for nama in [
            "/kerja/grup.txt",
            "/kerja/root.txt",
            "/kerja/punya-sendiri.txt",
            "/etc/situs.conf",
        ] {
            assert_eq!(fs.isi(nama).as_deref(), Some("baru"), "{nama}");
        }
        assert_eq!(
            fs.hak("/kerja/grup.txt"),
            (0o664, 33, 33),
            "ditulis langsung: pemiliknya tetap"
        );
        assert_eq!(
            fs.hak("/kerja/punya-sendiri.txt"),
            (0o640, 1000, 33),
            "grupnya dipertahankan"
        );
        assert_eq!(
            fs.hak("/kerja/root.txt"),
            (0o644, 1000, 1000),
            "tidak bisa ditulisi, hanya bisa diganti"
        );
        assert_eq!(fs.isi("/etc/rahasia.conf").as_deref(), Some("lama"));
        assert!(
            !fs.semua().iter().any(|n| n.contains("goshell")),
            "{:?}",
            fs.semua()
        );
    }

    // Ditulis langsung lalu terhenti: hasilnya memang tidak lengkap, dan itu yang dikatakan
    let batal = Arc::new(AtomicBool::new(false));
    let b = batal.clone();
    let batal_di_tengah = Arc::new(P {
        batal,
        saat_jalan: Some(Box::new(move |done| {
            if done > 0 {
                b.store(true, Ordering::SeqCst)
            }
        })),
    });
    let besar = tulis(&dir, "situs.conf", &"z".repeat(1 << 20));
    let teks = pesan(c.upload(besar, "/etc".into(), batal_di_tengah).await);
    assert!(
        teks.contains("/etc/situs.conf: isinya belum lengkap") && teks.contains("dibatalkan"),
        "{teks}"
    );
    // Batal sebelum mulai: file tidak disentuh
    c.list("/etc".into()).await.unwrap(); // tulisan yang sudah terkirim selesai dikerjakan server
    let sebelum = fs.lock().unwrap().isi("/etc/situs.conf");
    assert!(matches!(
        c.upload(tulis(&dir, "situs.conf", "x"), "/etc".into(), sudah_batal())
            .await,
        Err(CoreError::Cancelled)
    ));
    assert_eq!(fs.lock().unwrap().isi("/etc/situs.conf"), sebelum);
    c.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn isi_file_rahasia_tidak_sempat_terbaca_orang_lain() {
    let dir = lokal("rahasia");
    let mut m = MemFs::baru();
    m.folder("/kerja");
    m.file("/kerja/id_rsa", "kunci lama", 0o600);
    let (fs, _, c) = sambung(m).await;
    let dilihat = Arc::new(Mutex::new(vec![]));
    let (f, d) = (fs.clone(), dilihat.clone());
    let pantau = Arc::new(P {
        batal: Default::default(),
        saat_jalan: Some(Box::new(move |_| {
            let fs = f.lock().unwrap();
            d.lock().unwrap().extend(
                fs.semua()
                    .iter()
                    .filter(|n| n.ends_with(".goshell-part"))
                    .map(|n| fs.hak(n).0),
            );
        })),
    });
    c.upload(
        tulis(&dir, "id_rsa", &"k".repeat(600_000)),
        "/kerja".into(),
        pantau,
    )
    .await
    .unwrap();
    let dilihat = dilihat.lock().unwrap();
    assert!(
        !dilihat.is_empty() && dilihat.iter().all(|m| *m == 0o600),
        "izin file sementara: {dilihat:?}"
    );
    c.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unduhan_folder_menyebutkan_yang_tidak_ikut() {
    let dir = lokal("unduh");
    let mut m = MemFs::baru();
    (m.uid, m.grup) = (1000, vec![1000]);
    for d in [
        "/luar",
        "/kerja",
        "/kerja/sub",
        "/kerja/kosong",
        "/kerja/tertutup",
    ] {
        m.folder(d);
    }
    m.file("/luar/isi.txt", "dari luar", 0o644);
    m.file("/kerja/sub/a.txt", "a", 0o644);
    m.file("/kerja/README", "besar", 0o644);
    m.file("/kerja/readme", "kecil", 0o644);
    m.file("/kerja/log-10:30.txt", "log", 0o644);
    m.file("/kerja/rahasia", "x", 0o000);
    m.tautan("/kerja/ke-file", "../luar/isi.txt");
    m.tautan("/kerja/ke-folder", "/luar");
    m.tautan("/kerja/ke-induk", "..");
    m.tautan("/kerja/rusak", "/tidak/ada");
    m.khusus("/kerja/pipa", memfs::FIFO);
    m.khusus("/kerja/sock", memfs::SOCK);
    m.node.get_mut("/kerja/tertutup").unwrap().mode = 0;
    let (fs, _, c) = sambung(m).await;

    let r = c
        .download_checked("/kerja".into(), dir.to_string_lossy().into_owned(), p())
        .await
        .unwrap();
    assert_eq!(PathBuf::from(&r.path), dir.join("kerja"));
    let baca = |n: &str| {
        std::fs::read_to_string(dir.join("kerja").join(n)).unwrap_or_else(|e| panic!("{n}: {e}"))
    };
    assert_eq!(baca("sub/a.txt"), "a");
    assert_eq!(baca("ke-file"), "dari luar");
    assert_eq!(baca("log-10_30.txt"), "log");
    assert!(
        dir.join("kerja").join("kosong").is_dir(),
        "folder kosong ikut"
    );
    let mut lewat = r.skipped.clone();
    lewat.sort();
    assert_eq!(
        lewat,
        [
            "/kerja/ke-folder: tautan ke folder",
            "/kerja/ke-induk: tautan ke folder",
            "/kerja/pipa: bukan file biasa",
            "/kerja/rahasia: akses ditolak server",
            "/kerja/rusak: tautan rusak",
            "/kerja/sock: bukan file biasa",
            "/kerja/tertutup: akses ditolak server",
        ]
    );
    assert!(
        r.renamed
            .contains(&"/kerja/log-10:30.txt → log-10_30.txt".to_string()),
        "{:?}",
        r.renamed
    );
    if cfg!(windows) {
        // README dan readme file yang sama di Windows: keduanya tetap terunduh
        let mut dua = [baca("README"), baca("readme (1)")];
        dua.sort();
        assert_eq!(dua, ["besar", "kecil"]);
        assert_eq!(r.renamed.len(), 2, "{:?}", r.renamed);
    }

    // `download` lama: sisanya tetap terunduh, tetapi hasilnya kesalahan yang menjelaskan
    let teks = pesan(
        c.download("/kerja".into(), dir.to_string_lossy().into_owned(), p())
            .await,
    );
    assert!(
        teks.contains("selesai, kecuali 7 item tidak ikut"),
        "{teks}"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("kerja (1)").join("sub").join("a.txt")).unwrap(),
        "a"
    );

    // Satu file dengan nama khas Linux
    let r = c
        .download_checked(
            "/kerja/log-10:30.txt".into(),
            dir.to_string_lossy().into_owned(),
            p(),
        )
        .await
        .unwrap();
    assert_eq!(
        (PathBuf::from(&r.path), r.renamed.len()),
        (dir.join("log-10_30.txt"), 1)
    );
    assert!(matches!(
        c.download(
            "/kerja/log-10:30.txt".into(),
            dir.to_string_lossy().into_owned(),
            p()
        )
        .await,
        Err(CoreError::UnsafePath { .. })
    ));

    // Gagal di tengah: tidak meninggalkan file setengah jadi
    fs.lock()
        .unwrap()
        .file("/kerja/besar.bin", &"y".repeat(2 << 20), 0o644);
    fs.lock().unwrap().ganggu = vec![Ganggu {
        op: "isi",
        path: "besar.bin",
        lewati: 4,
        jawab: Some(StatusCode::Failure),
    }];
    pesan(
        c.download_checked(
            "/kerja/besar.bin".into(),
            dir.to_string_lossy().into_owned(),
            p(),
        )
        .await,
    );
    assert!(!dir.join("besar.bin").exists());
    // Dibatalkan sebelum daftar selesai dibaca: folder tujuan belum dibuat
    assert!(matches!(
        c.download_checked(
            "/kerja".into(),
            dir.to_string_lossy().into_owned(),
            sudah_batal()
        )
        .await,
        Err(CoreError::Cancelled)
    ));
    assert!(!dir.join("kerja (2)").exists());
    c.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nama_yang_sudah_dipakai_tidak_ditimpa() {
    let dir = lokal("nama");
    let mut m = MemFs::baru();
    m.rename_menimpa = true; // server yang menimpa diam-diam
    m.folder("/kerja");
    m.folder("/kerja/folder");
    m.file("/kerja/a.txt", "a", 0o644);
    m.file("/kerja/b.txt", "b", 0o644);
    let (fs, _, c) = sambung(m).await;
    assert!(
        pesan(c.rename("/kerja/a.txt".into(), "/kerja/b.txt".into()).await)
            .contains("nama itu sudah dipakai")
    );
    assert!(pesan(c.mkdir("/kerja/a.txt".into()).await).contains("nama itu sudah dipakai"));
    c.rename("/kerja/a.txt".into(), "/kerja/A.txt".into())
        .await
        .unwrap(); // hanya beda huruf besar/kecil
    assert_eq!(isi_kerja(&fs), ["A.txt", "b.txt", "folder"]);
    assert_eq!(fs.lock().unwrap().isi("/kerja/b.txt").as_deref(), Some("b"));

    // File menggantikan folder, atau folder menggantikan file: ditolak
    assert!(
        pesan(
            c.upload_as(tulis(&dir, "x", "x"), "/kerja/folder".into(), p())
                .await
        )
        .contains("sudah ada sebagai folder")
    );
    let folder = dir.join("b.txt.d");
    std::fs::create_dir_all(&folder).unwrap();
    assert!(
        pesan(
            c.upload_as(
                folder.to_string_lossy().into_owned(),
                "/kerja/b.txt".into(),
                p()
            )
            .await
        )
        .contains("sudah ada sebagai file")
    );
    c.close().await;
}

/// Junction (Windows, tidak butuh hak admin) atau symlink di folder yang diunggah: isinya ikut, yang menunjuk ke induknya tidak membuat putaran.
#[tokio::test(flavor = "multi_thread")]
async fn tautan_lokal_ikut_terunggah() {
    let dir = lokal("tautan-lokal");
    let (proyek, luar) = (dir.join("proyek"), dir.join("luar"));
    for d in [proyek.join("sub"), luar.clone()] {
        std::fs::create_dir_all(d).unwrap();
    }
    tulis(&proyek.join("sub"), "a.txt", "a");
    tulis(&luar, "b.txt", "b");
    #[cfg(unix)]
    let junction = |di: &std::path::Path, ke: &std::path::Path| {
        std::os::unix::fs::symlink(ke, di).unwrap();
    };
    #[cfg(windows)]
    let junction = |di: &std::path::Path, ke: &std::path::Path| {
        let ok = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(di)
            .arg(ke)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "mklink /J");
    };
    junction(&proyek.join("ke-luar"), &luar);
    junction(&proyek.join("sub").join("ke-induk"), &proyek);
    junction(&luar.join("balik"), &proyek);
    let mut m = MemFs::baru();
    m.folder("/kerja");
    let (fs, _, c) = sambung(m).await;
    c.upload(proyek.to_string_lossy().into_owned(), "/kerja".into(), p())
        .await
        .unwrap();
    assert_eq!(
        isi_kerja(&fs),
        [
            "proyek",
            "proyek/ke-luar",
            "proyek/ke-luar/b.txt",
            "proyek/sub",
            "proyek/sub/a.txt"
        ]
    );
    c.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn server_tanpa_sftp_langsung_ketahuan() {
    dir_uji();
    let port = sshd::start(
        Opts {
            host_seed: 9,
            tanpa_sftp: true,
            ..Default::default()
        },
        0,
    )
    .await;
    let mulai = std::time::Instant::now();
    let teks = match SftpClient::connect(target(port)).await {
        Err(CoreError::UnknownHostKey {
            host, port, pubkey, ..
        }) => {
            goshell_core::known_hosts_trust(host, port, pubkey).unwrap();
            pesan(SftpClient::connect(target(port)).await)
        }
        other => pesan(other),
    };
    assert!(teks.contains("tidak menyediakan SFTP"), "{teks}");
    assert!(mulai.elapsed().as_secs() < 10, "{:?}", mulai.elapsed());
}

/// Aturan yang sama terhadap `sftp-server` OpenSSH sungguhan (WSL): `GOSHELL_TEST_WSL=Ubuntu cargo test --test sftp_aman`.
#[tokio::test(flavor = "multi_thread")]
async fn openssh_sungguhan() {
    let Ok(distro) = std::env::var("GOSHELL_TEST_WSL") else {
        eprintln!("dilewati: GOSHELL_TEST_WSL tidak di-set");
        return;
    };
    let wsl = |user: &str, cmd: &str| {
        let o = std::process::Command::new("wsl.exe")
            .args(["-d", &distro, "-u", user, "--", "sh", "-c", cmd])
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "{cmd}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    };
    let akar = format!("/tmp/goshell-uji-{}", std::process::id());
    wsl(
        "root",
        &format!(
            "set -e; mkdir -p {akar}/data {akar}/kerja/dalam {akar}/tertutup; cd {akar}; echo -n penting > data/penting.txt; \
         ln -s ../data kerja/ke-data; ln -s ../../data kerja/dalam/ke-data; ln -s /tidak/ada kerja/dalam/rusak; mkfifo kerja/dalam/pipa; \
         echo -n lama > kerja/a.conf; chown 33:33 kerja/a.conf; chmod 640 kerja/a.conf; ln -s a.conf kerja/tautan.conf; \
         echo -n lama > tertutup/punya-nobody.conf; chown nobody:nogroup tertutup/punya-nobody.conf"
        ),
    );
    let server = |user: &str| Opts {
        program: Some(
            [
                "wsl.exe",
                "-d",
                &distro,
                "-u",
                user,
                "-e",
                "/usr/lib/openssh/sftp-server",
            ]
            .map(String::from)
            .to_vec(),
        ),
        ..Default::default()
    };
    let dir = lokal("openssh");

    let port = layani(server("root")).await;
    let c = SftpClient::connect(target(port)).await.unwrap();
    let kerja = format!("{akar}/kerja");
    let d: Vec<_> = c
        .list(kerja.clone())
        .await
        .unwrap()
        .into_iter()
        .map(|e| (e.name, e.is_dir, e.is_symlink))
        .collect();
    assert_eq!(
        d,
        [
            ("dalam".into(), true, false),
            ("ke-data".into(), true, true),
            ("a.conf".into(), false, false),
            ("tautan.conf".into(), false, true)
        ] as [(String, bool, bool); 4]
    );
    // Menimpa lewat tautan: file tujuannya yang berubah, pemilik & izinnya tetap; nama yang belum ada dibuat baru
    let besar = "isi baru ".repeat(100_000);
    c.upload(tulis(&dir, "tautan.conf", &besar), kerja.clone(), p())
        .await
        .unwrap();
    c.upload(tulis(&dir, "baru.txt", "baru"), kerja.clone(), p())
        .await
        .unwrap();
    assert_eq!(
        wsl(
            "root",
            &format!(
                "cd {kerja}; stat -c '%a %u:%g %s' a.conf; readlink tautan.conf; stat -c '%a %u:%g' baru.txt; ls -A | sort | tr '\\n' ' '"
            )
        ),
        format!(
            "640 33:33 {}\na.conf\n644 0:0\na.conf baru.txt dalam ke-data tautan.conf",
            besar.len()
        )
    );
    // Unduh folder yang berisi pipa dan tautan
    let r = c
        .download_checked(kerja.clone(), dir.to_string_lossy().into_owned(), p())
        .await
        .unwrap();
    assert_eq!(r.skipped.len(), 4, "{:?}", r.skipped);
    assert_eq!(
        std::fs::read_to_string(dir.join("kerja").join("a.conf")).unwrap(),
        besar
    );
    // Hapus: isi folder tujuan tautan tetap ada
    c.remove(format!("{kerja}/ke-data")).await.unwrap();
    c.remove(kerja).await.unwrap();
    assert_eq!(
        wsl("root", &format!("ls {akar}; cat {akar}/data/penting.txt")),
        "data\ntertutup\npenting"
    );
    c.close().await;

    // Pengguna biasa: file sendiri di folder yang tidak bisa ditulisi
    let port = layani(server("nobody")).await;
    let c = SftpClient::connect(target(port)).await.unwrap();
    c.upload(
        tulis(&dir, "punya-nobody.conf", "baru"),
        format!("{akar}/tertutup"),
        p(),
    )
    .await
    .unwrap();
    assert!(
        pesan(
            c.upload(
                tulis(&dir, "lain.conf", "baru"),
                format!("{akar}/tertutup"),
                p()
            )
            .await
        )
        .contains("akses ditolak")
    );
    assert_eq!(
        wsl(
            "root",
            &format!("cat {akar}/tertutup/punya-nobody.conf; ls {akar}/tertutup")
        ),
        "barupunya-nobody.conf"
    );
    c.close().await;
    wsl("root", &format!("rm -rf {akar}"));
}

/// Transfer antarserver lewat komputer ini: izin asal tidak menjadi lebih terbuka, dan skrip tetap bisa dijalankan.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn izin_asal_bertahan_lewat_komputer_ini() {
    let dir = lokal("relay-izin");
    let mut m = MemFs::baru();
    for d in ["/asal", "/tujuan"] {
        m.folder(d);
    }
    m.file("/asal/kunci", "rahasia", 0o600);
    m.file("/asal/jalan.sh", "#!/bin/sh", 0o755);
    let (fs, _, c) = sambung(m).await;
    for (nama, izin) in [("kunci", 0o600), ("jalan.sh", 0o755)] {
        let sela = dir.join(nama).to_string_lossy().into_owned();
        c.download_file(format!("/asal/{nama}"), sela.clone(), p())
            .await
            .unwrap();
        c.upload_file(sela, "/tujuan".into(), p()).await.unwrap();
        let mode = fs.lock().unwrap().node[&format!("/tujuan/{nama}")].mode;
        assert_eq!(mode & 0o777, izin, "{nama}");
    }
}
