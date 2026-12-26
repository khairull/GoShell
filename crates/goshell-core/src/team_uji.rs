//! Ketahanan fitur Team terhadap server Nextcloud tiruan: gangguan di tengah jalan, pekerjaan saat offline, dan beberapa
//! perangkat. Tes di dalam crate karena perlu memundurkan waktu record dan membuat isian yang ditolak validasi.

use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::Arc;
use std::time::Duration;

use crate::model::{DbConnection, Host, now_ms};
use crate::sync::NextcloudAccount;
use crate::team::{
    MemberProposalSnapshot, TeamBundle, TeamMemberStatus, TeamRecordKind, TeamRole, TeamSyncResult,
};
use crate::vault::Vault;

const MENIT: i64 = 60_000;

pub(crate) struct Uji {
    dir: PathBuf,
    server: String,
    mock: Child,
}

impl Drop for Uji {
    fn drop(&mut self) {
        let _ = self.mock.kill();
        let _ = self.mock.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Uji {
    /// `None` bila Python tidak ada (tes dilewati, sama seperti tests/team_nextcloud.rs).
    pub(crate) async fn mulai(nama: &str) -> Option<Self> {
        let python = ["python", "python3"].into_iter().find(|p| {
            Command::new(p)
                .arg("--version")
                .output()
                .is_ok_and(|o| o.status.success())
        })?;
        let dir = std::env::temp_dir().join(format!("goshell-uji-{nama}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("server")).unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mock = Command::new(python)
            .arg(
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../scripts/test-nextcloud-mock.py"),
            )
            .arg(port.to_string())
            .arg(dir.join("server"))
            .arg(dir.join("mock.log"))
            .spawn()
            .unwrap();
        let u = Self {
            dir,
            server: format!("http://127.0.0.1:{port}"),
            mock,
        };
        for _ in 0..300 {
            if crate::sync::nextcloud_login_start(u.server.clone())
                .await
                .is_ok()
            {
                return Some(u);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("mock Nextcloud tidak siap dalam 30 detik");
    }

    pub(crate) fn akun(&self, u: &str) -> NextcloudAccount {
        NextcloudAccount {
            server: self.server.clone(),
            login_name: u.into(),
            app_password: format!("pw-{u}"),
        }
    }

    pub(crate) fn vault(&self, nama: &str) -> Arc<Vault> {
        let v = Vault::create(
            self.dir
                .join(format!("{nama}.goshell"))
                .to_string_lossy()
                .into(),
            "rahasia-panjang-1".into(),
        )
        .unwrap();
        v.set_missing_share_interval(Duration::ZERO);
        v
    }

    /// Perangkat kedua milik pengguna yang sama: salinan vault saat ini.
    pub(crate) fn perangkat_kedua(&self, v: &Vault, nama: &str) -> Arc<Vault> {
        let path = self
            .dir
            .join(format!("{nama}.goshell"))
            .to_string_lossy()
            .to_string();
        std::fs::write(&path, v.encrypted_blob().unwrap()).unwrap();
        let v = Vault::unlock(path, "rahasia-panjang-1".into()).unwrap();
        v.set_missing_share_interval(Duration::ZERO);
        v
    }

    /// Aturan: (regex terhadap "METODE /jalur", kode jawaban, isi jawaban).
    pub(crate) fn ganggu(&self, aturan: &[(&str, u16, &str)]) {
        self.tulis_gangguan(
            aturan
                .iter()
                .map(|(c, k, i)| serde_json::json!({ "cocok": c, "kode": k, "isi": i }))
                .collect(),
        );
    }

    /// Permintaan yang cocok tetap dikerjakan server, tetapi aplikasi menerima jawaban gagal.
    pub(crate) fn hilangkan_jawaban(&self, cocok: &str) {
        self.tulis_gangguan(vec![
            serde_json::json!({ "cocok": cocok, "kode": 502, "jalankan": true }),
        ]);
    }

    fn tulis_gangguan(&self, v: Vec<serde_json::Value>) {
        std::fs::write(
            self.dir.join("server/gangguan.json"),
            serde_json::to_vec(&v).unwrap(),
        )
        .unwrap();
    }

    pub(crate) fn pulih(&self) {
        std::fs::remove_file(self.dir.join("server/gangguan.json")).unwrap();
    }

    /// Salinan vault pribadi milik akun `uji`.
    pub(crate) fn berkas_vault(&self) -> Vec<u8> {
        std::fs::read(self.dir.join("server/vault.goshell")).unwrap()
    }

    pub(crate) fn catatan(&self) -> String {
        std::fs::read_to_string(self.dir.join("mock.log")).unwrap_or_default()
    }
}

fn host(label: &str) -> Host {
    serde_json::from_value(serde_json::json!({
        "id": "", "hostname": "10.0.0.1", "label": label, "tags": [], "color": "#22C55E", "port": 22, "username": "root",
        "auth": "password", "password": "pw", "updated_at": 0, "deleted": false
    }))
    .unwrap()
}

fn tambah_host(v: &Arc<Vault>, team: &str, label: &str) -> String {
    let id = v.upsert_host(host(label)).unwrap().id;
    v.team_set_record_scope(
        TeamRecordKind::Host,
        id.clone(),
        Some(team.into()),
        None,
        false,
    )
    .unwrap();
    id
}

/// Mundurkan waktu ubah satu host, seolah dibuat sekian menit yang lalu.
fn mundurkan(v: &Vault, id: &str, menit: i64) {
    v.mutate(|d| {
        d.hosts.iter_mut().find(|h| h.id == id).unwrap().updated_at -= menit * MENIT;
        Ok(())
    })
    .unwrap();
}

fn punya(v: &Vault, label: &str) -> bool {
    v.hosts().iter().any(|h| h.label == label)
}

async fn sinkron(v: &Arc<Vault>, a: &NextcloudAccount, terapkan: bool) -> TeamSyncResult {
    v.clone().team_sync_run(a.clone(), terapkan).await.unwrap()
}

/// Sinkron yang harus bersih: tidak ada team yang gagal maupun peringatan.
async fn sinkron_bersih(v: &Arc<Vault>, a: &NextcloudAccount) {
    let r = sinkron(v, a, true).await;
    assert!(
        r.failed_teams.is_empty() && r.report.warnings.is_empty(),
        "{}: {r:?}",
        a.login_name
    );
}

struct Tim {
    u: Uji,
    id: String,
    ketua: Arc<Vault>,
    ka: NextcloudAccount,
    admin: Arc<Vault>,
    aa: NextcloudAccount,
    anggota: Arc<Vault>,
    ma: NextcloudAccount,
}

/// Team berisi Ketua (`master`), Admin (`member1`), dan anggota (`member2`), semuanya sudah mutakhir, dengan host "Awal".
async fn tim(nama: &str) -> Option<Tim> {
    let u = Uji::mulai(nama).await?;
    let (ka, aa, ma) = (u.akun("master"), u.akun("member1"), u.akun("member2"));
    let (ketua, admin, anggota) = (u.vault("ketua"), u.vault("admin"), u.vault("anggota"));
    let id = ketua
        .clone()
        .team_create("Tim".into(), ka.clone())
        .await
        .unwrap()
        .id;
    let awal = tambah_host(&ketua, &id, "Awal");
    mundurkan(&ketua, &awal, 60);
    sinkron_bersih(&ketua, &ka).await;
    for (v, a) in [(&admin, &aa), (&anggota, &ma)] {
        let inv = ketua
            .clone()
            .team_invite(id.clone(), a.login_name.clone(), ka.clone())
            .await
            .unwrap();
        v.clone()
            .team_join(inv.invite_code, a.clone())
            .await
            .unwrap();
    }
    sinkron_bersih(&ketua, &ka).await;
    ketua
        .team_set_member_role(id.clone(), "member1".into(), TeamRole::Admin)
        .unwrap();
    sinkron_bersih(&ketua, &ka).await;
    for _ in 0..2 {
        sinkron_bersih(&admin, &aa).await;
        sinkron_bersih(&anggota, &ma).await;
        sinkron_bersih(&ketua, &ka).await;
    }
    assert_eq!(admin.teams()[0].role, TeamRole::Admin);
    assert!(punya(&admin, "Awal") && punya(&anggota, "Awal"));
    Some(Tim {
        u,
        id,
        ketua,
        ka,
        admin,
        aa,
        anggota,
        ma,
    })
}

/// Host yang ditambahkan Ketua saat offline tidak boleh dihapus oleh paket Admin yang dibuat sebelum host itu terbit.
#[tokio::test(flavor = "multi_thread")]
async fn host_ketua_saat_offline_tidak_terhapus_paket_admin() {
    let Some(t) = tim("offline-ketua").await else {
        return;
    };
    let h = tambah_host(&t.ketua, &t.id, "Offline-Ketua");
    mundurkan(&t.ketua, &h, 20); // dibuat 20 menit yang lalu, belum pernah terkirim
    tambah_host(&t.admin, &t.id, "Dari-Admin");
    sinkron_bersih(&t.admin, &t.aa).await;
    sinkron_bersih(&t.ketua, &t.ka).await;
    assert!(
        punya(&t.ketua, "Offline-Ketua"),
        "host baru Ketua terhapus oleh paket Admin yang belum mengenalnya"
    );
    assert!(punya(&t.ketua, "Dari-Admin"));
    sinkron_bersih(&t.anggota, &t.ma).await;
    assert!(punya(&t.anggota, "Offline-Ketua") && punya(&t.anggota, "Dari-Admin"));
    sinkron_bersih(&t.admin, &t.aa).await;
    sinkron_bersih(&t.ketua, &t.ka).await;
    assert!(punya(&t.admin, "Offline-Ketua") && punya(&t.ketua, "Offline-Ketua"));
}

/// Kebalikannya: host yang ditambahkan Admin saat offline tidak boleh dihapus oleh paket Ketua yang terbit di sela itu.
#[tokio::test(flavor = "multi_thread")]
async fn host_admin_saat_offline_tidak_terhapus_paket_ketua() {
    let Some(t) = tim("offline-admin").await else {
        return;
    };
    let h = tambah_host(&t.admin, &t.id, "Offline-Admin");
    mundurkan(&t.admin, &h, 20);
    tambah_host(&t.ketua, &t.id, "Dari-Ketua");
    sinkron_bersih(&t.ketua, &t.ka).await;
    sinkron_bersih(&t.admin, &t.aa).await;
    assert!(
        punya(&t.admin, "Offline-Admin"),
        "host baru Admin terhapus oleh paket Ketua yang belum mengenalnya"
    );
    sinkron_bersih(&t.ketua, &t.ka).await;
    sinkron_bersih(&t.anggota, &t.ma).await;
    for v in [&t.ketua, &t.admin, &t.anggota] {
        assert!(punya(v, "Offline-Admin") && punya(v, "Dari-Ketua"));
    }
}

/// Mengeluarkan item dari team tetap berlaku di semua pihak, siapa pun yang mengeluarkannya.
#[tokio::test(flavor = "multi_thread")]
async fn item_yang_dikeluarkan_dari_team_hilang_di_semua_pihak() {
    let Some(t) = tim("cabut-item").await else {
        return;
    };
    let awal = t.ketua.hosts()[0].id.clone();
    // Oleh Admin: menjadi host pribadinya, hilang di pihak lain
    t.admin
        .team_set_record_scope(TeamRecordKind::Host, awal, None, None, false)
        .unwrap();
    sinkron_bersih(&t.admin, &t.aa).await;
    let r = sinkron(&t.ketua, &t.ka, false).await; // Ketua menunda: hanya dilaporkan, tetapi sudah berlaku bagi anggota
    assert_eq!(r.changes.len(), 1, "{r:?}");
    assert!(punya(&t.ketua, "Awal"));
    sinkron_bersih(&t.anggota, &t.ma).await;
    assert!(!punya(&t.anggota, "Awal"));
    let r = sinkron(&t.ketua, &t.ka, false).await;
    assert_eq!(
        r.changes.len(),
        1,
        "tetap menunggu selama belum diterapkan: {r:?}"
    );
    sinkron_bersih(&t.ketua, &t.ka).await;
    assert!(!punya(&t.ketua, "Awal") && punya(&t.admin, "Awal"));

    // Oleh Ketua: menjadi host pribadinya, hilang di Admin & anggota
    let h = tambah_host(&t.ketua, &t.id, "Kedua");
    mundurkan(&t.ketua, &h, 30);
    for _ in 0..2 {
        sinkron_bersih(&t.ketua, &t.ka).await;
        sinkron_bersih(&t.admin, &t.aa).await;
        sinkron_bersih(&t.anggota, &t.ma).await;
    }
    assert!(punya(&t.admin, "Kedua") && punya(&t.anggota, "Kedua"));
    t.ketua
        .team_set_record_scope(TeamRecordKind::Host, h, None, None, false)
        .unwrap();
    sinkron_bersih(&t.ketua, &t.ka).await;
    sinkron_bersih(&t.admin, &t.aa).await;
    sinkron_bersih(&t.anggota, &t.ma).await;
    assert!(!punya(&t.admin, "Kedua") && !punya(&t.anggota, "Kedua") && punya(&t.ketua, "Kedua"));
    sinkron_bersih(&t.ketua, &t.ka).await;
    assert!(punya(&t.ketua, "Kedua"));
}

/// Jaringan putus di tengah rotasi kunci: anggota yang tersisa tidak boleh kehilangan akses untuk seterusnya.
#[tokio::test(flavor = "multi_thread")]
async fn rotasi_kunci_yang_terputus_dilanjutkan() {
    let Some(t) = tim("rotasi").await else { return };
    t.u.ganggu(&[("PUT .*/keys/", 503, "")]);
    assert!(
        t.ketua
            .clone()
            .team_remove_member(t.id.clone(), "member1".into(), t.ka.clone())
            .await
            .is_err()
    );
    t.u.pulih();
    tambah_host(&t.ketua, &t.id, "Sesudah-rotasi");
    sinkron_bersih(&t.ketua, &t.ka).await;
    assert_eq!(t.ketua.teams()[0].epoch, 2);
    sinkron_bersih(&t.anggota, &t.ma).await;
    assert!(
        punya(&t.anggota, "Sesudah-rotasi"),
        "anggota tersisa harus menerima kunci baru"
    );
}

/// Share anggota yang dikeluarkan gagal dicabut: dicoba lagi sampai berhasil, dan akses anggota itu benar-benar berakhir.
#[tokio::test(flavor = "multi_thread")]
async fn pencabutan_share_yang_gagal_dicoba_lagi() {
    let Some(t) = tim("share").await else { return };
    t.u.ganggu(&[("DELETE .*/shares/", 503, "")]);
    let _ = t
        .ketua
        .clone()
        .team_remove_member(t.id.clone(), "member2".into(), t.ka.clone())
        .await;
    let r = sinkron(&t.ketua, &t.ka, true).await;
    assert!(
        r.report.warnings.iter().any(|w| w.contains("member2")),
        "kegagalan harus terlihat: {r:?}"
    );
    t.u.pulih();
    sinkron_bersih(&t.ketua, &t.ka).await;
    assert_eq!(t.u.catatan().matches("dicabut oleh master").count(), 1);
    for _ in 0..3 {
        sinkron(&t.anggota, &t.ma, true).await;
    }
    assert!(t.anggota.teams().is_empty() && !punya(&t.anggota, "Awal"));
    sinkron_bersih(&t.admin, &t.aa).await;
    sinkron_bersih(&t.ketua, &t.ka).await;
    assert_eq!(
        t.u.catatan().matches("dicabut oleh master").count(),
        1,
        "cukup sekali"
    );
}

/// Mengundang anggota tidak boleh menerbitkan paket tanpa pembaruan Admin yang belum diterapkan Ketua.
#[tokio::test(flavor = "multi_thread")]
async fn undangan_tidak_membuang_pembaruan_admin_yang_tertunda() {
    let Some(t) = tim("undangan").await else {
        return;
    };
    let h = tambah_host(&t.admin, &t.id, "Dari-Admin");
    mundurkan(&t.admin, &h, 20);
    sinkron_bersih(&t.admin, &t.aa).await;
    assert_eq!(sinkron(&t.ketua, &t.ka, false).await.changes.len(), 1);
    t.ketua
        .clone()
        .team_invite(t.id.clone(), "member3".into(), t.ka.clone())
        .await
        .unwrap();
    sinkron_bersih(&t.anggota, &t.ma).await;
    assert!(
        punya(&t.anggota, "Dari-Admin"),
        "pembaruan Admin hilang dari paket karena undangan"
    );
    sinkron_bersih(&t.admin, &t.aa).await;
    assert!(
        punya(&t.admin, "Dari-Admin"),
        "Admin kehilangan host-nya sendiri"
    );
    sinkron_bersih(&t.ketua, &t.ka).await;
    assert!(punya(&t.ketua, "Dari-Admin"));
}

#[tokio::test(flavor = "multi_thread")]
async fn undangan_yang_tidak_mungkin_berhasil_ditolak() {
    let Some(t) = tim("undangan-tolak").await else {
        return;
    };
    // Folder team & kunci tanda tangan hanya dipegang Ketua
    let e = t
        .admin
        .clone()
        .team_invite(t.id.clone(), "member3".into(), t.aa.clone())
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("Ketua"), "{e}");
    // Mengundang ulang anggota aktif akan menurunkannya menjadi "menunggu" dan memutus aksesnya
    let e = t
        .ketua
        .clone()
        .team_invite(t.id.clone(), "MEMBER1".into(), t.ka.clone())
        .await
        .unwrap_err()
        .to_string();
    assert!(e.contains("anggota aktif"), "{e}");
    assert!(
        t.ketua
            .team_members(t.id.clone())
            .iter()
            .all(|m| m.status == TeamMemberStatus::Active)
    );
}

/// Kode undangan yang dibuat sebelum kunci dirotasi tetap bisa dipakai.
#[tokio::test(flavor = "multi_thread")]
async fn bergabung_setelah_kunci_dirotasi() {
    let Some(t) = tim("gabung-rotasi").await else {
        return;
    };
    let (baru, xa) = (t.u.vault("baru"), t.u.akun("member3"));
    let inv = t
        .ketua
        .clone()
        .team_invite(t.id.clone(), "member3".into(), t.ka.clone())
        .await
        .unwrap();
    t.ketua
        .clone()
        .team_remove_member(t.id.clone(), "member2".into(), t.ka.clone())
        .await
        .unwrap();
    baru.clone()
        .team_join(inv.invite_code, xa.clone())
        .await
        .expect("kode undangan masih berlaku");
    sinkron_bersih(&t.ketua, &t.ka).await;
    sinkron_bersih(&baru, &xa).await;
    assert!(punya(&baru, "Awal"));
    assert_eq!(baru.teams()[0].epoch, 2);
}

/// Server gagal: team tidak boleh dianggap bubar selagi anggota masih memegang aksesnya.
#[tokio::test(flavor = "multi_thread")]
async fn bubarkan_team_menunggu_server() {
    let Some(t) = tim("bubar").await else { return };
    t.u.ganggu(&[("DELETE ", 503, "")]);
    assert!(
        t.ketua
            .clone()
            .team_dissolve(t.id.clone(), t.ka.clone(), true)
            .await
            .is_err()
    );
    assert!(
        t.ketua.teams().len() == 1 && punya(&t.ketua, "Awal"),
        "tidak ada yang berubah selama server belum selesai"
    );
    t.u.pulih();
    t.ketua
        .clone()
        .team_dissolve(t.id.clone(), t.ka.clone(), false)
        .await
        .unwrap();
    assert!(t.ketua.teams().is_empty() && punya(&t.ketua, "Awal"));
    for _ in 0..3 {
        sinkron(&t.anggota, &t.ma, true).await;
    }
    assert!(t.anggota.teams().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn buat_team_yang_gagal_tidak_meninggalkan_team_rusak() {
    let Some(u) = Uji::mulai("buat").await else {
        return;
    };
    let (ketua, ka) = (u.vault("ketua"), u.akun("master"));
    u.ganggu(&[("MKCOL ", 503, "")]);
    assert!(
        ketua
            .clone()
            .team_create("Tim".into(), ka.clone())
            .await
            .is_err()
    );
    assert!(
        ketua.teams().is_empty(),
        "team tanpa folder di server tidak akan pernah bisa sinkron"
    );
    u.pulih();
    let id = ketua
        .clone()
        .team_create("Tim".into(), ka.clone())
        .await
        .unwrap()
        .id;
    tambah_host(&ketua, &id, "Web");
    sinkron_bersih(&ketua, &ka).await;
}

/// Permintaan Admin yang sudah dijalankan tidak boleh mengeluarkan anggota yang kemudian diundang lagi oleh Ketua.
#[tokio::test(flavor = "multi_thread")]
async fn permintaan_admin_yang_lama_tidak_berlaku_untuk_undangan_baru() {
    let Some(t) = tim("permintaan").await else {
        return;
    };
    t.admin
        .clone()
        .team_remove_member(t.id.clone(), "member2".into(), t.aa.clone())
        .await
        .unwrap();
    sinkron_bersih(&t.admin, &t.aa).await;
    sinkron(&t.ketua, &t.ka, true).await;
    assert_eq!(
        t.ketua.team_members(t.id.clone()).len(),
        1,
        "permintaan Admin dijalankan Ketua"
    );
    // Admin offline: permintaannya masih ada di server saat Ketua mengundang anggota itu lagi
    t.ketua
        .clone()
        .team_invite(t.id.clone(), "member2".into(), t.ka.clone())
        .await
        .unwrap();
    t.ketua
        .mutate(|d| {
            d.teams[0]
                .members
                .iter_mut()
                .filter(|m| m.login == "member2")
                .for_each(|m| m.invited_at += 10 * MENIT);
            Ok(())
        })
        .unwrap();
    sinkron(&t.ketua, &t.ka, true).await;
    assert_eq!(
        t.ketua.team_members(t.id.clone()).len(),
        2,
        "undangan baru tidak boleh dibatalkan permintaan lama"
    );
}

/// Paket Admin yang baru saja diturunkan berisi seluruh data team: bukan usulan anggota.
#[tokio::test(flavor = "multi_thread")]
async fn paket_admin_yang_diturunkan_bukan_usulan() {
    let Some(t) = tim("turun").await else { return };
    t.ketua
        .team_set_member_role(t.id.clone(), "member1".into(), TeamRole::Member)
        .unwrap();
    let r = sinkron(&t.ketua, &t.ka, true).await;
    assert_eq!(r.report.new_proposals, 0);
    assert!(t.ketua.team_proposals(t.id.clone()).is_empty());
}

/// Satu isian yang ditolak validasi dilewati dan dilaporkan; item lain di team itu tetap jalan ke semua pihak.
#[tokio::test(flavor = "multi_thread")]
async fn satu_isian_ditolak_tidak_menghentikan_team() {
    let Some(t) = tim("isian").await else { return };
    for (v, label) in [(&t.admin, "Rusak-Admin"), (&t.ketua, "Rusak-Ketua")] {
        let id = tambah_host(v, &t.id, label);
        v.mutate(|d| {
            d.hosts.iter_mut().find(|h| h.id == id).unwrap().hostname =
                "-oProxyCommand=calc".into();
            Ok(())
        })
        .unwrap();
    }
    tambah_host(&t.admin, &t.id, "Baik-Admin");
    tambah_host(&t.ketua, &t.id, "Baik-Ketua");
    sinkron(&t.admin, &t.aa, true).await;
    let r = sinkron(&t.ketua, &t.ka, true).await;
    assert!(
        r.failed_teams.is_empty() && r.report.warnings.iter().any(|w| w.contains("Rusak-Admin")),
        "{r:?}"
    );
    assert!(punya(&t.ketua, "Baik-Admin") && !punya(&t.ketua, "Rusak-Admin"));
    let r = sinkron(&t.anggota, &t.ma, true).await;
    assert!(
        r.failed_teams.is_empty() && r.report.warnings.iter().any(|w| w.contains("Rusak-Ketua")),
        "{r:?}"
    );
    assert!(punya(&t.anggota, "Baik-Admin") && punya(&t.anggota, "Baik-Ketua"));
    assert!(!punya(&t.anggota, "Rusak-Ketua") && !punya(&t.anggota, "Rusak-Admin"));
}

/// Jawaban server yang bukan daftar share tidak boleh dihitung sebagai "share hilang".
#[tokio::test(flavor = "multi_thread")]
async fn jawaban_share_yang_aneh_bukan_pencabutan() {
    let Some(t) = tim("share-aneh").await else {
        return;
    };
    t.u.ganggu(&[(
        "GET .*/shares\\?",
        200,
        r#"{"ocs":{"meta":{"status":"failure"},"data":null}}"#,
    )]);
    for _ in 0..4 {
        assert!(
            t.anggota
                .clone()
                .team_sync_run(t.ma.clone(), true)
                .await
                .is_err()
        );
    }
    t.u.pulih();
    assert!(punya(&t.anggota, "Awal") && t.anggota.teams().len() == 1);
    sinkron_bersih(&t.anggota, &t.ma).await;
}

/// Dua perangkat Ketua: yang belum menerima kunci baru tidak boleh menerbitkan data dengan kunci lama, dan catatan team
/// dari kedua perangkat digabung tanpa saling membuang.
#[tokio::test(flavor = "multi_thread")]
async fn dua_perangkat_ketua_tidak_saling_membuang() {
    let Some(t) = tim("dua-perangkat").await else {
        return;
    };
    let kedua = t.u.perangkat_kedua(&t.ketua, "ketua-2");
    // Perangkat 1 mengeluarkan anggota (kunci dirotasi) dan mengundang orang baru; perangkat 2 belum tahu
    t.ketua
        .clone()
        .team_remove_member(t.id.clone(), "member2".into(), t.ka.clone())
        .await
        .unwrap();
    t.ketua
        .clone()
        .team_invite(t.id.clone(), "member3".into(), t.ka.clone())
        .await
        .unwrap();
    sinkron_bersih(&t.ketua, &t.ka).await;
    tambah_host(&kedua, &t.id, "Dari-2");
    assert!(
        kedua
            .clone()
            .team_sync_run(t.ka.clone(), true)
            .await
            .is_err(),
        "kunci lama tidak boleh dipakai menerbitkan"
    );
    sinkron_bersih(&t.admin, &t.aa).await;
    // Perangkat 2 mengubah catatan team belakangan, baru kemudian vault pribadinya bertemu
    kedua
        .team_set_api_shared(t.id.clone(), Some("[]".into()))
        .unwrap();
    kedua
        .merge_remote(t.ketua.encrypted_blob().unwrap())
        .unwrap();
    t.ketua
        .merge_remote(kedua.encrypted_blob().unwrap())
        .unwrap();
    for (nama, v) in [("perangkat 1", &t.ketua), ("perangkat 2", &kedua)] {
        assert_eq!(v.teams()[0].epoch, 2, "{nama}: kunci baru hilang");
        let mut m: Vec<_> = v
            .team_members(t.id.clone())
            .into_iter()
            .map(|m| m.login)
            .collect();
        m.sort();
        assert_eq!(m, ["member1", "member3"], "{nama}");
        assert_eq!(v.team_api_bundles().len(), 1, "{nama}: koleksi API hilang");
        sinkron_bersih(v, &t.ka).await;
    }
    sinkron_bersih(&t.admin, &t.aa).await;
    assert!(punya(&t.admin, "Dari-2") && punya(&t.admin, "Awal"));
}

/// Sinkron yang sedang berjalan tidak boleh menerbitkan data dengan kunci lama tepat setelah anggota dikeluarkan.
#[tokio::test(flavor = "multi_thread")]
async fn sinkron_bersamaan_dengan_pengeluaran_anggota() {
    let Some(t) = tim("bersamaan").await else {
        return;
    };
    for i in 0..3 {
        tambah_host(&t.ketua, &t.id, &format!("Web-{i}"));
        let (v, a) = (t.ketua.clone(), t.ka.clone());
        let jalan = tokio::spawn(async move { v.team_sync_run(a, true).await });
        tokio::time::sleep(Duration::from_millis(15 * i)).await;
        if i == 1 {
            t.ketua
                .clone()
                .team_remove_member(t.id.clone(), "member2".into(), t.ka.clone())
                .await
                .unwrap();
        }
        jalan.await.unwrap().unwrap();
    }
    sinkron_bersih(&t.admin, &t.aa).await;
    assert!(punya(&t.admin, "Web-2"));
}

/// Usulan memakai ID buatan pengusul: integrasi tidak boleh menimpa data lain di vault Ketua.
#[tokio::test(flavor = "multi_thread")]
async fn usulan_ber_id_sama_tidak_menimpa_data_ketua() {
    let Some(t) = tim("usulan").await else { return };
    let pribadi = t.ketua.upsert_host(host("Pribadi-Ketua")).unwrap().id;
    let awal = t
        .ketua
        .hosts()
        .iter()
        .find(|h| h.label == "Awal")
        .unwrap()
        .id
        .clone();
    let usulan = |id: &str, label: &str| Host {
        id: id.into(),
        updated_at: now_ms(),
        proposed_team_id: Some(t.id.clone()),
        ..host(label)
    };
    let hosts = vec![
        usulan(&pribadi, "Server baru"),
        usulan(&awal, "Server baru"),
        usulan("sah", "Usulan-sah"),
    ];
    t.ketua
        .mutate(|d| {
            let bundle = TeamBundle {
                team_id: t.id.clone(),
                epoch: 1,
                updated_at: now_ms(),
                hosts,
                ..Default::default()
            };
            d.teams[0].member_snapshots = vec![MemberProposalSnapshot {
                member_login: "member2".into(),
                synced_at: now_ms(),
                bundle,
            }];
            Ok(())
        })
        .unwrap();
    let integrasi = |id: &str| {
        t.ketua.team_decide_proposal(
            t.id.clone(),
            "member2".into(),
            TeamRecordKind::Host,
            id.into(),
            true,
            false,
        )
    };
    assert!(integrasi(&pribadi).is_err() && integrasi(&awal).is_err());
    assert!(
        punya(&t.ketua, "Pribadi-Ketua")
            && punya(&t.ketua, "Awal")
            && !punya(&t.ketua, "Server baru")
    );
    integrasi("sah").unwrap();
    integrasi("sah").unwrap(); // usulan yang sama dari pengusul yang sama boleh diperbarui
    assert!(punya(&t.ketua, "Usulan-sah"));
}

fn id_host(v: &Vault, label: &str) -> String {
    v.hosts()
        .into_iter()
        .find(|h| h.label == label)
        .unwrap_or_else(|| panic!("tidak ada host {label}"))
        .id
}

fn bagikan(v: &Vault, kind: TeamRecordKind, id: &str, team: Option<&str>, tanpa_rahasia: bool) {
    v.team_set_record_scope(kind, id.into(), team.map(Into::into), None, tanpa_rahasia)
        .unwrap();
}

/// Usulkan satu host baru ke team.
fn usulkan(v: &Vault, team: &str, label: &str) -> String {
    let id = v.upsert_host(host(label)).unwrap().id;
    v.team_set_record_scope(
        TeamRecordKind::Host,
        id.clone(),
        None,
        Some(team.into()),
        false,
    )
    .unwrap();
    id
}

impl Tim {
    /// Satu putaran sinkron bersih untuk semua pihak: Ketua, lalu Admin dan anggota, lalu Ketua lagi.
    async fn putaran(&self) {
        for (v, a) in [
            (&self.ketua, &self.ka),
            (&self.admin, &self.aa),
            (&self.anggota, &self.ma),
            (&self.ketua, &self.ka),
        ] {
            sinkron_bersih(v, a).await;
        }
    }

    fn usulan(&self) -> Vec<String> {
        let mut l: Vec<_> = self
            .ketua
            .team_proposals(self.id.clone())
            .into_iter()
            .map(|p| p.label)
            .collect();
        l.sort();
        l
    }
}

/// Vault dibuka dengan akun lain di server yang sama: bukan berarti aksesnya dicabut, dan data team tidak boleh terbit di
/// akun itu.
#[tokio::test(flavor = "multi_thread")]
async fn akun_lain_di_server_yang_sama_tidak_menghapus_data_team() {
    let Some(t) = tim("akun-lain").await else {
        return;
    };
    let lain = t.u.akun("member3");
    for v in [&t.anggota, &t.ketua] {
        for _ in 0..4 {
            let e = v
                .clone()
                .team_sync_run(lain.clone(), true)
                .await
                .unwrap_err()
                .to_string();
            assert!(e.contains("member3"), "{e}");
        }
        assert!(v.teams().len() == 1 && punya(v, "Awal"));
    }
    assert!(
        !t.u.dir.join("server/users/member3/GoShell").exists(),
        "data team terbit di akun lain"
    );
    t.putaran().await;
}

/// Usulan ditarik tepat saat Ketua menerimanya, lalu pengusulnya diangkat menjadi Admin: item pribadinya yang ber-ID sama
/// bukan tanda bahwa item team itu dikeluarkan.
#[tokio::test(flavor = "multi_thread")]
async fn usulan_yang_ditarik_bukan_pengeluaran_item() {
    let Some(t) = tim("tarik").await else { return };
    let x = usulkan(&t.anggota, &t.id, "Usulan");
    sinkron_bersih(&t.anggota, &t.ma).await;
    sinkron_bersih(&t.ketua, &t.ka).await;
    t.ketua
        .team_decide_proposal(
            t.id.clone(),
            "member2".into(),
            TeamRecordKind::Host,
            x.clone(),
            true,
            false,
        )
        .unwrap();
    bagikan(&t.anggota, TeamRecordKind::Host, &x, None, false);
    t.ketua
        .team_set_member_role(t.id.clone(), "member2".into(), TeamRole::Admin)
        .unwrap();
    t.putaran().await;
    t.putaran().await;
    assert_eq!(t.anggota.teams()[0].role, TeamRole::Admin);
    assert!(
        punya(&t.ketua, "Usulan") && punya(&t.admin, "Usulan"),
        "item team hilang karena item pribadi Admin"
    );
    assert!(
        t.anggota
            .hosts()
            .iter()
            .any(|h| h.id == x && h.team_id.is_none()),
        "item pribadinya tetap pribadi"
    );
}

/// Item yang dibagikan Ketua tanpa rahasia: perubahan Admin tidak boleh menghapus atau menyebarkan password Ketua.
#[tokio::test(flavor = "multi_thread")]
async fn password_ketua_aman_dari_perubahan_admin() {
    let Some(t) = tim("tanpa-rahasia").await else {
        return;
    };
    let id = t.ketua.upsert_host(host("Rahasia")).unwrap().id;
    bagikan(&t.ketua, TeamRecordKind::Host, &id, Some(&t.id), true);
    t.putaran().await;
    let ambil = |v: &Arc<Vault>| v.hosts().into_iter().find(|h| h.id == id).unwrap();
    assert!(ambil(&t.admin).password.is_none());
    t.admin
        .upsert_host(Host {
            label: "Rahasia-2".into(),
            ..ambil(&t.admin)
        })
        .unwrap();
    bagikan(&t.admin, TeamRecordKind::Host, &id, Some(&t.id), false); // "tanpa rahasia" dimatikan
    sinkron_bersih(&t.admin, &t.aa).await;
    t.putaran().await;
    let h = ambil(&t.ketua);
    assert_eq!(
        (h.label.as_str(), h.password.as_deref(), h.strip_secrets),
        ("Rahasia-2", Some("pw"), true)
    );
    for v in [&t.admin, &t.anggota] {
        let h = ambil(v);
        assert_eq!(
            (h.label.as_str(), h.password.as_deref(), h.strip_secrets),
            ("Rahasia-2", None, true)
        );
    }
}

/// Dua perangkat milik anggota yang sama: paket dari perangkat yang tertinggal menimpa usulan, tetapi tidak untuk seterusnya.
#[tokio::test(flavor = "multi_thread")]
async fn usulan_yang_tertimpa_perangkat_lain_dikirim_lagi() {
    let Some(t) = tim("tertimpa").await else {
        return;
    };
    let kedua = t.u.perangkat_kedua(&t.anggota, "anggota-2");
    usulkan(&t.anggota, &t.id, "Usulan");
    sinkron_bersih(&t.anggota, &t.ma).await;
    sinkron_bersih(&t.ketua, &t.ka).await;
    assert_eq!(t.usulan(), ["Usulan"]);
    sinkron_bersih(&kedua, &t.ma).await; // belum mengenal usulan itu
    sinkron_bersih(&t.ketua, &t.ka).await;
    assert!(t.usulan().is_empty());
    // Vault pribadinya bertemu: isi paketnya kembali persis seperti yang pernah dikirim perangkat pertama
    kedua
        .merge_remote(t.anggota.encrypted_blob().unwrap())
        .unwrap();
    sinkron_bersih(&kedua, &t.ma).await;
    sinkron_bersih(&t.ketua, &t.ka).await;
    assert_eq!(t.usulan(), ["Usulan"]);
    // Tertimpa lagi, dan perangkat yang tertinggal tidak pernah aktif lagi: dikirim ulang saat aplikasi dibuka berikutnya
    let berkas = std::fs::read_dir(t.u.dir.join("server/users/member2/GoShell/team-out"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::remove_file(berkas.join("member.goshell")).unwrap();
    let dibuka_lagi = t.u.perangkat_kedua(&t.anggota, "anggota-3");
    sinkron_bersih(&dibuka_lagi, &t.ma).await;
    assert!(berkas.join("member.goshell").exists());
}

/// Usulan yang ditarik sesudah kunci team dirotasi juga harus hilang di sisi Ketua.
#[tokio::test(flavor = "multi_thread")]
async fn usulan_yang_ditarik_sesudah_rotasi_hilang_di_ketua() {
    let Some(t) = tim("tarik-rotasi").await else {
        return;
    };
    let x = usulkan(&t.anggota, &t.id, "Usulan");
    sinkron_bersih(&t.anggota, &t.ma).await;
    sinkron_bersih(&t.ketua, &t.ka).await;
    assert_eq!(t.usulan(), ["Usulan"]);
    t.ketua
        .clone()
        .team_remove_member(t.id.clone(), "member1".into(), t.ka.clone())
        .await
        .unwrap();
    bagikan(&t.anggota, TeamRecordKind::Host, &x, None, false);
    sinkron_bersih(&t.anggota, &t.ma).await;
    sinkron_bersih(&t.ketua, &t.ka).await;
    assert!(t.usulan().is_empty());
}

/// Koleksi API bersama: perubahan Ketua maupun Admin sampai ke semua pihak, termasuk saat Ketua menunda.
#[tokio::test(flavor = "multi_thread")]
async fn koleksi_api_sampai_ke_semua_pihak() {
    let Some(t) = tim("api").await else { return };
    let api = |v: &Arc<Vault>| v.team_api_bundles().pop().map(|b| b.json);
    let isi = |n: u8| Some(format!("[{{\"versi\":{n}}}]"));
    t.ketua.team_set_api_shared(t.id.clone(), isi(1)).unwrap();
    t.putaran().await;
    assert!(api(&t.admin) == isi(1) && api(&t.anggota) == isi(1));

    t.admin.team_set_api_shared(t.id.clone(), isi(2)).unwrap();
    sinkron_bersih(&t.admin, &t.aa).await;
    let r = sinkron(&t.ketua, &t.ka, false).await;
    assert!(
        r.changes.len() == 1 && r.changes[0].api_changed && r.changes[0].from_admin,
        "{r:?}"
    );
    assert_eq!(api(&t.ketua), isi(1), "Ketua menunda");
    sinkron_bersih(&t.anggota, &t.ma).await;
    assert_eq!(api(&t.anggota), isi(2), "anggota lain tidak menunggu Ketua");
    t.putaran().await;
    assert!(api(&t.ketua) == isi(2) && api(&t.admin) == isi(2));

    // Admin mengubah saat offline, lalu Ketua mengubah belakangan: versi Ketua yang dipakai
    t.admin.team_set_api_shared(t.id.clone(), isi(3)).unwrap();
    tokio::time::sleep(Duration::from_millis(5)).await;
    t.ketua.team_set_api_shared(t.id.clone(), isi(4)).unwrap();
    sinkron_bersih(&t.admin, &t.aa).await;
    t.putaran().await;
    t.putaran().await;
    for v in [&t.ketua, &t.admin, &t.anggota] {
        assert_eq!(api(v), isi(4));
    }
    t.ketua.team_set_api_shared(t.id.clone(), None).unwrap();
    t.putaran().await;
    t.putaran().await;
    for v in [&t.ketua, &t.admin, &t.anggota] {
        assert_eq!(api(v), None);
    }
}

/// Host dipindah Ketua dari satu team ke team lain dan sebaliknya: anggota kedua team tetap memilikinya.
#[tokio::test(flavor = "multi_thread")]
async fn host_yang_dipindah_ke_team_lain_tetap_ada() {
    let Some(t) = tim("pindah").await else { return };
    let b = t
        .ketua
        .clone()
        .team_create("Tim B".into(), t.ka.clone())
        .await
        .unwrap()
        .id;
    let inv = t
        .ketua
        .clone()
        .team_invite(b.clone(), "member2".into(), t.ka.clone())
        .await
        .unwrap();
    t.anggota
        .clone()
        .team_join(inv.invite_code, t.ma.clone())
        .await
        .unwrap();
    t.putaran().await;
    let awal = id_host(&t.ketua, "Awal");
    for tujuan in [&b, &t.id, &b, &t.id] {
        bagikan(&t.ketua, TeamRecordKind::Host, &awal, Some(tujuan), false);
        t.putaran().await;
        sinkron_bersih(&t.anggota, &t.ma).await;
        let h = t
            .anggota
            .hosts()
            .into_iter()
            .find(|h| h.id == awal)
            .expect("host hilang di anggota kedua team");
        assert_eq!(h.team_id.as_ref(), Some(tujuan));
        assert_eq!(
            punya(&t.admin, "Awal"),
            *tujuan == t.id,
            "Admin hanya mengikuti team pertama"
        );
        assert_eq!(
            t.ketua
                .hosts()
                .iter()
                .find(|h| h.id == awal)
                .unwrap()
                .team_id
                .as_ref(),
            Some(tujuan)
        );
    }
}

/// Keluar dari team atau membubarkannya tidak menghidupkan item yang sudah dihapus.
#[tokio::test(flavor = "multi_thread")]
async fn item_terhapus_tetap_terhapus_setelah_team_berakhir() {
    let Some(t) = tim("berakhir").await else {
        return;
    };
    tambah_host(&t.ketua, &t.id, "Bertahan");
    t.putaran().await;
    t.ketua.delete_host(id_host(&t.ketua, "Awal")).unwrap();
    t.putaran().await;
    t.admin
        .clone()
        .team_leave(t.id.clone(), t.aa.clone())
        .await
        .unwrap();
    assert!(t.admin.hosts().is_empty() && t.admin.teams().is_empty());
    t.ketua
        .clone()
        .team_dissolve(t.id.clone(), t.ka.clone(), false)
        .await
        .unwrap();
    let hosts = t.ketua.hosts();
    assert!(
        hosts.len() == 1 && hosts[0].label == "Bertahan" && hosts[0].team_id.is_none(),
        "{hosts:?}"
    );
}

/// Permintaan Admin mengeluarkan anggota tetap sampai walau team belum berisi aset apa pun.
#[tokio::test(flavor = "multi_thread")]
async fn permintaan_admin_di_team_kosong() {
    let Some(u) = Uji::mulai("kosong").await else {
        return;
    };
    let (ka, aa, ma) = (u.akun("master"), u.akun("member1"), u.akun("member2"));
    let (ketua, admin, anggota) = (u.vault("ketua"), u.vault("admin"), u.vault("anggota"));
    let id = ketua
        .clone()
        .team_create("Kosong".into(), ka.clone())
        .await
        .unwrap()
        .id;
    for (v, a) in [(&admin, &aa), (&anggota, &ma)] {
        let inv = ketua
            .clone()
            .team_invite(id.clone(), a.login_name.clone(), ka.clone())
            .await
            .unwrap();
        v.clone()
            .team_join(inv.invite_code, a.clone())
            .await
            .unwrap();
    }
    sinkron_bersih(&ketua, &ka).await;
    ketua
        .team_set_member_role(id.clone(), "member1".into(), TeamRole::Admin)
        .unwrap();
    sinkron_bersih(&ketua, &ka).await;
    sinkron_bersih(&admin, &aa).await;
    admin
        .clone()
        .team_remove_member(id.clone(), "member2".into(), aa.clone())
        .await
        .unwrap();
    sinkron_bersih(&admin, &aa).await;
    let r = sinkron(&ketua, &ka, true).await;
    assert!(
        r.report
            .warnings
            .iter()
            .any(|w| w.contains("member2") && w.contains("Admin")),
        "{r:?}"
    );
    assert_eq!(ketua.team_members(id.clone()).len(), 1);
}

/// Undangan buatan orang lain yang memakai ID team milik korban ditolak; team aslinya tidak tersentuh.
#[tokio::test(flavor = "multi_thread")]
async fn undangan_ber_id_team_yang_sudah_ada_ditolak() {
    let Some(t) = tim("undangan-palsu").await else {
        return;
    };
    let (jahat, xa) = (t.u.vault("jahat"), t.u.akun("member3"));
    jahat
        .clone()
        .team_create("Palsu".into(), xa.clone())
        .await
        .unwrap();
    jahat
        .mutate(|d| {
            d.teams[0].id = t.id.clone();
            Ok(())
        })
        .unwrap();
    for (korban, a) in [(&t.ketua, &t.ka), (&t.anggota, &t.ma)] {
        let inv = jahat
            .clone()
            .team_invite(t.id.clone(), a.login_name.clone(), xa.clone())
            .await
            .unwrap();
        let e = korban
            .clone()
            .team_join(inv.invite_code, a.clone())
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains("Palsu"), "{e}");
        assert!(
            korban.teams().len() == 1
                && korban.teams()[0].master_login == "master"
                && punya(korban, "Awal")
        );
    }
    t.putaran().await;
}

/// Agent forwarding milik Ketua bertahan saat Admin mengubah hal lain, tetapi mati bila tujuannya diganti Admin.
#[tokio::test(flavor = "multi_thread")]
async fn agent_forwarding_ketua_hanya_untuk_tujuan_yang_sama() {
    let Some(t) = tim("forwarding").await else {
        return;
    };
    let ambil = |v: &Arc<Vault>| v.hosts().pop().unwrap();
    t.ketua
        .upsert_host(Host {
            agent_forwarding: true,
            ..ambil(&t.ketua)
        })
        .unwrap();
    t.putaran().await;
    assert!(!ambil(&t.admin).agent_forwarding && !ambil(&t.anggota).agent_forwarding);
    t.admin
        .upsert_host(Host {
            label: "Awal-2".into(),
            ..ambil(&t.admin)
        })
        .unwrap();
    sinkron_bersih(&t.admin, &t.aa).await;
    t.putaran().await;
    assert!(ambil(&t.ketua).label == "Awal-2" && ambil(&t.ketua).agent_forwarding);
    t.admin
        .upsert_host(Host {
            hostname: "10.9.9.9".into(),
            ..ambil(&t.admin)
        })
        .unwrap();
    sinkron_bersih(&t.admin, &t.aa).await;
    t.putaran().await;
    assert!(ambil(&t.ketua).hostname == "10.9.9.9" && !ambil(&t.ketua).agent_forwarding);
}

/// Koneksi database lewat tunnel: host tunnel dan jump host-nya ikut dibagikan, lalu ikut hilang saat tidak dipakai lagi.
#[tokio::test(flavor = "multi_thread")]
async fn dependensi_tunnel_ikut_dibagikan_dan_ditarik() {
    let Some(t) = tim("dependensi").await else {
        return;
    };
    let loncat = t.ketua.upsert_host(host("Loncat")).unwrap().id;
    let terowongan = t
        .ketua
        .upsert_host(Host {
            jump_host_id: Some(loncat),
            ..host("Terowongan")
        })
        .unwrap()
        .id;
    let db: DbConnection = serde_json::from_value(serde_json::json!({
        "id": "", "label": "DB", "engine": "postgres", "host": "10.0.0.5", "port": 5432, "username": "app", "password": "pw",
        "database": "app", "file_path": "", "tls": false, "ssh_host_id": terowongan, "color": "#336791", "updated_at": 0, "deleted": false
    }))
    .unwrap();
    let db = t.ketua.upsert_database(db).unwrap().id;
    bagikan(&t.ketua, TeamRecordKind::Database, &db, Some(&t.id), false);
    t.putaran().await;
    t.putaran().await;
    for v in [&t.admin, &t.anggota] {
        assert!(punya(v, "Terowongan") && punya(v, "Loncat") && v.databases().len() == 1);
    }
    bagikan(&t.ketua, TeamRecordKind::Database, &db, None, false);
    t.putaran().await;
    t.putaran().await;
    for v in [&t.admin, &t.anggota] {
        assert!(!punya(v, "Terowongan") && !punya(v, "Loncat") && v.databases().is_empty());
    }
    assert!(
        punya(&t.ketua, "Terowongan")
            && punya(&t.ketua, "Loncat")
            && t.ketua.databases().len() == 1
    );
}
