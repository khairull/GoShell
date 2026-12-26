//! Tes end-to-end fitur Team GoShell terhadap server Nextcloud tiruan (`scripts/test-nextcloud-mock.py`).
//!
//! Membuktikan seluruh 5 keputusan rancangan:
//! 1. Master membuat team & mengundang member (kode undangan di luar aplikasi, share baca-saja).
//! 2. Member bergabung & menerima host team (dengan rahasia dan `strip_secrets=true`) TANPA `known_hosts`.
//! 3. Member tidak bisa mengubah/menghapus host team biasa, tetapi bisa mengisi kredensial lokal pada host
//!    `strip_secrets=true` (dan kredensial lokal dipertahankan saat sync berikutnya).
//! 4. Member menambah 2 host: 1 diusulkan ke team (diintegrasikan master → tersebar ke member2),
//!    1 diusulkan lalu dipilih "Biarkan milik member" (tetap terlihat baca-saja di daftar Data Member).
//!    Host pribadi member yang TIDAK diusulkan tidak pernah terlihat oleh master.
//! 5. Master mengeluarkan member1 → share dicabut, kunci team dirotasi (epoch 2), member2 tetap menerima
//!    pembaruan dengan kunci baru, daftar kredensial yang perlu dirotasi dikembalikan. Setelah beberapa sync tanpa
//!    share, data team di perangkat member1 dihapus otomatis (data pribadinya tetap).
//! 6. Admin (member2) menambah snippet team & mengeluarkan member3 → snippet tidak hilang, Ketua yang mencabut share
//!    & merotasi kunci (epoch 3), member3 kehilangan data team.
//! 7. Ketua membubarkan team → aset kembali pribadi di sisi Ketua, data team di perangkat Admin ikut dibersihkan.

use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::Duration;

use goshell_core::{
    Host, NextcloudAccount, Snippet, TeamMemberStatus, TeamRecordKind, TeamReviewDecision,
    TeamRole, Vault,
};

struct Mock(Child);
impl Drop for Mock {
    fn drop(&mut self) {
        let _ = self.0.kill();
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn host(label: &str, ip: &str, pw: Option<&str>) -> Host {
    serde_json::from_value(serde_json::json!({
        "id": "", "hostname": ip, "label": label, "tags": [], "color": "#22C55E",
        "port": 22, "username": "root", "auth": "password", "password": pw, "updated_at": 0, "deleted": false
    }))
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn team_nextcloud_end_to_end() {
    let python = ["python", "python3"].into_iter().find(|p| {
        Command::new(p)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    });
    let Some(python) = python else {
        eprintln!("Python tidak ada — tes dilewati");
        return;
    };
    let dir: PathBuf = std::env::temp_dir().join(format!("goshell-team-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let port = free_port();
    let script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts/test-nextcloud-mock.py");
    let _mock = Mock(
        Command::new(python)
            .arg(&script)
            .arg(port.to_string())
            .arg(dir.join("server"))
            .arg(dir.join("mock.log"))
            .spawn()
            .expect("jalankan mock"),
    );
    let server = format!("http://127.0.0.1:{port}");
    // Tunggu mock siap. Saat seluruh suite berjalan (CPU/disk sibuk) Python bisa butuh lebih dari 5 detik untuk
    // start; dulu tes lanjut tanpa server dan gagal acak. Sekarang tunggu hingga 30 detik dan gagal dengan jelas.
    let mut ready = false;
    for _ in 0..300 {
        if goshell_core::nextcloud_login_start(server.clone())
            .await
            .is_ok()
        {
            ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        ready,
        "mock Nextcloud tidak siap dalam 30 detik (lihat {})",
        dir.join("mock.log").display()
    );

    let acc_master = NextcloudAccount {
        server: server.clone(),
        login_name: "master".into(),
        app_password: "pw-master".into(),
    };
    let acc_m1 = NextcloudAccount {
        server: server.clone(),
        login_name: "member1".into(),
        app_password: "pw-member1".into(),
    };
    let acc_m2 = NextcloudAccount {
        server: server.clone(),
        login_name: "member2".into(),
        app_password: "pw-member2".into(),
    };

    let v_master = Vault::create(
        dir.join("master.goshell").to_string_lossy().into(),
        "master-password-1".into(),
    )
    .unwrap();
    let v_m1 = Vault::create(
        dir.join("m1.goshell").to_string_lossy().into(),
        "member1-password-1".into(),
    )
    .unwrap();
    v_m1.set_missing_share_interval(std::time::Duration::ZERO); // pencabutan diuji tanpa jeda
    let v_m2 = Vault::create(
        dir.join("m2.goshell").to_string_lossy().into(),
        "member2-password-1".into(),
    )
    .unwrap();
    // Pencabutan akses diuji tanpa menunggu jeda antarhitungan
    v_m1.set_missing_share_interval(Duration::ZERO);
    v_m2.set_missing_share_interval(Duration::ZERO);

    // Master punya known_hosts (TIDAK boleh bocor ke member!)
    let kh_path = dir.join("kh.txt");
    std::fs::write(&kh_path, "10.0.0.10 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl\n").unwrap();
    assert_eq!(
        v_master
            .import_known_hosts_file(kh_path.to_string_lossy().into())
            .unwrap(),
        1
    );
    assert_eq!(v_master.known_hosts().len(), 1);

    // 1. Master buat team & masukkan 2 host (1 penuh dengan password, 1 tanpa rahasia)
    let team = v_master
        .clone()
        .team_create("Tim CSIRT".into(), acc_master.clone())
        .await
        .unwrap();
    assert_eq!(team.role, TeamRole::Master);
    assert_eq!(team.epoch, 1);

    let h_shared = v_master
        .upsert_host(host("Prod-API", "10.0.0.10", Some("pw-bersama")))
        .unwrap();
    let h_strip = v_master
        .upsert_host(host("Prod-DB", "10.0.0.20", Some("pw-rahasia-master")))
        .unwrap();
    v_master
        .team_set_record_scope(
            TeamRecordKind::Host,
            h_shared.id.clone(),
            Some(team.id.clone()),
            None,
            false,
        )
        .unwrap();
    v_master
        .team_set_record_scope(
            TeamRecordKind::Host,
            h_strip.id.clone(),
            Some(team.id.clone()),
            None,
            true,
        )
        .unwrap();
    v_master
        .clone()
        .team_sync_all(acc_master.clone())
        .await
        .unwrap();

    // 2. Undang member1 (pakai username) & member2 (pakai EMAIL → resolusi otomatis lewat OCS Sharee API)
    let inv1 = v_master
        .clone()
        .team_invite(team.id.clone(), "member1".into(), acc_master.clone())
        .await
        .unwrap();
    let inv2 = v_master
        .clone()
        .team_invite(
            team.id.clone(),
            "member2@contoh.go.id".into(),
            acc_master.clone(),
        )
        .await
        .unwrap();
    assert_eq!(
        inv2.member_login, "member2",
        "email harus teresolusi ke username Nextcloud"
    );
    // Email yang tidak terdaftar ditolak dengan error jelas
    assert!(
        v_master
            .clone()
            .team_invite(
                team.id.clone(),
                "tidakada@contoh.go.id".into(),
                acc_master.clone()
            )
            .await
            .is_err()
    );

    // Kode salah ditolak
    assert!(
        v_m1.clone()
            .team_join("XXXX-YYYY-ZZZZ".into(), acc_m1.clone())
            .await
            .is_err()
    );
    let joined1 = v_m1
        .clone()
        .team_join(inv1.invite_code, acc_m1.clone())
        .await
        .unwrap();
    assert_eq!(joined1.role, TeamRole::Member);
    v_m2.clone()
        .team_join(inv2.invite_code, acc_m2.clone())
        .await
        .unwrap();

    // Verifikasi: member1 menerima kedua host, TANPA known_hosts, dan Prod-DB tanpa password!
    assert!(
        v_m1.known_hosts().is_empty(),
        "known_hosts TIDAK boleh dibagikan ke member"
    );
    let m1_hosts = v_m1.hosts();
    assert_eq!(m1_hosts.len(), 2);
    let m1_api = m1_hosts.iter().find(|h| h.label == "Prod-API").unwrap();
    assert_eq!(m1_api.password.as_deref(), Some("pw-bersama"));
    let m1_db = m1_hosts.iter().find(|h| h.label == "Prod-DB").unwrap();
    assert_eq!(
        m1_db.password, None,
        "strip_secrets=true harus mengosongkan password"
    );
    assert!(m1_db.strip_secrets);

    // 3. Member1 tidak boleh mengubah/hapus Prod-API (baca-saja), TAPI boleh isi kredensial sendiri di Prod-DB
    assert!(
        v_m1.upsert_host(Host {
            label: "Ubah".into(),
            ..m1_api.clone()
        })
        .is_err()
    );
    assert!(v_m1.delete_host(m1_api.id.clone()).is_err());
    let m1_db_cred = v_m1
        .upsert_host(Host {
            password: Some("pw-lokal-m1".into()),
            ..m1_db.clone()
        })
        .unwrap();
    assert_eq!(m1_db_cred.password.as_deref(), Some("pw-lokal-m1"));

    // Master sync → mengaktifkan member1 & member2 (kunci terbungkus X25519 dikirim)
    let r = v_master
        .clone()
        .team_sync_all(acc_master.clone())
        .await
        .unwrap();
    assert_eq!(r.members_activated, 2);
    assert!(
        v_master
            .team_members(team.id.clone())
            .iter()
            .all(|m| m.status == TeamMemberStatus::Active)
    );

    // 4. Member1 menambah 3 host: 1 pribadi (tidak diusulkan), 1 diusulkan (akan diintegrasikan), 1 diusulkan (biarkan milik member)
    let _h_priv = v_m1
        .upsert_host(host("Laptop-Pribadi", "192.168.1.99", Some("priv")))
        .unwrap();
    let h_prop_ok = v_m1
        .upsert_host(host("Web-Baru", "10.0.0.30", Some("pw-web")))
        .unwrap();
    let h_prop_keep = v_m1
        .upsert_host(host("Lab-Member1", "10.0.0.31", Some("pw-lab")))
        .unwrap();
    v_m1.team_set_record_scope(
        TeamRecordKind::Host,
        h_prop_ok.id.clone(),
        None,
        Some(team.id.clone()),
        false,
    )
    .unwrap();
    v_m1.team_set_record_scope(
        TeamRecordKind::Host,
        h_prop_keep.id.clone(),
        None,
        Some(team.id.clone()),
        false,
    )
    .unwrap();

    // Member1 sync → unggah usulan + cek kredensial lokal Prod-DB tetap bertahan
    v_m1.clone().team_sync_all(acc_m1.clone()).await.unwrap();
    assert_eq!(
        v_m1.hosts()
            .iter()
            .find(|h| h.label == "Prod-DB")
            .unwrap()
            .password
            .as_deref(),
        Some("pw-lokal-m1")
    );

    // Master sync → menerima 2 usulan (host pribadi TIDAK masuk)
    let r = v_master
        .clone()
        .team_sync_all(acc_master.clone())
        .await
        .unwrap();
    assert_eq!(r.new_proposals, 2);
    let props = v_master.team_proposals(team.id.clone());
    assert_eq!(props.len(), 2);
    assert!(props.iter().all(|p| p.label != "Laptop-Pribadi"));

    // Master putuskan: Web-Baru → Integrasikan; Lab-Member1 → Biarkan milik member
    v_master
        .team_decide_proposal(
            team.id.clone(),
            "member1".into(),
            TeamRecordKind::Host,
            h_prop_ok.id.clone(),
            true,
            false,
        )
        .unwrap();
    v_master
        .team_decide_proposal(
            team.id.clone(),
            "member1".into(),
            TeamRecordKind::Host,
            h_prop_keep.id.clone(),
            false,
            false,
        )
        .unwrap();

    // Master tetap melihat Lab-Member1 di daftar Data Member (decision = KeepMember)
    let props_after = v_master.team_proposals(team.id.clone());
    assert_eq!(
        props_after
            .iter()
            .find(|p| p.label == "Lab-Member1")
            .unwrap()
            .decision,
        TeamReviewDecision::KeepMember
    );
    // Web-Baru masuk ke vault master (dan Lab-Member1 TIDAK)
    assert!(
        v_master
            .hosts()
            .iter()
            .any(|h| h.label == "Web-Baru" && h.origin.as_deref() == Some("member1"))
    );
    assert!(!v_master.hosts().iter().any(|h| h.label == "Lab-Member1"));

    // Master sync → Web-Baru tersebar ke member2
    v_master
        .clone()
        .team_sync_all(acc_master.clone())
        .await
        .unwrap();
    v_m2.clone().team_sync_all(acc_m2.clone()).await.unwrap();
    assert!(v_m2.hosts().iter().any(|h| h.label == "Web-Baru"));
    assert!(!v_m2.hosts().iter().any(|h| h.label == "Lab-Member1"));

    // 5. Keluarkan member1 → rotasi kunci (epoch 2), daftar kredensial terpapar dikembalikan
    let exposed = v_master
        .clone()
        .team_remove_member(team.id.clone(), "member1".into(), acc_master.clone())
        .await
        .unwrap();
    assert!(
        exposed.iter().any(|s| s.contains("Prod-API")),
        "Prod-API punya password bersama → harus masuk peringatan rotasi"
    );
    assert!(
        !exposed.iter().any(|s| s.contains("Prod-DB")),
        "Prod-DB strip_secrets=true → tidak perlu masuk peringatan"
    );
    assert_eq!(v_master.teams()[0].epoch, 2);

    // Master tambah host baru setelah member1 keluar → member2 (aktif) menerimanya lewat kunci epoch 2, member1 TIDAK
    let h_after = v_master
        .upsert_host(host("Rahasia-Baru", "10.0.0.99", Some("pw-baru")))
        .unwrap();
    v_master
        .team_set_record_scope(
            TeamRecordKind::Host,
            h_after.id,
            Some(team.id.clone()),
            None,
            false,
        )
        .unwrap();
    v_master
        .clone()
        .team_sync_all(acc_master.clone())
        .await
        .unwrap();

    v_m2.clone().team_sync_all(acc_m2.clone()).await.unwrap();
    assert_eq!(v_m2.teams()[0].epoch, 2);
    assert!(v_m2.hosts().iter().any(|h| h.label == "Rahasia-Baru"));

    let r_m1 = v_m1.clone().team_sync_all(acc_m1.clone()).await.unwrap();
    assert!(
        !r_m1.warnings.is_empty(),
        "member1 harus mendapat peringatan akses dicabut"
    );
    assert!(!v_m1.hosts().iter().any(|h| h.label == "Rahasia-Baru"));

    // Setelah beberapa sync berturut-turut tanpa share, data team di perangkat member1 dibersihkan otomatis
    let mut revoked = r_m1.revoked_teams.clone();
    for _ in 0..2 {
        revoked = v_m1
            .clone()
            .team_sync_all(acc_m1.clone())
            .await
            .unwrap()
            .revoked_teams;
    }
    assert_eq!(
        revoked,
        vec!["Tim CSIRT".to_string()],
        "akses member1 harus dinyatakan dicabut"
    );
    assert!(v_m1.teams().is_empty());
    let m1_left: Vec<String> = v_m1.hosts().iter().map(|h| h.label.clone()).collect();
    assert!(
        !m1_left.iter().any(|l| l == "Prod-API" || l == "Prod-DB"),
        "host team harus terhapus: {m1_left:?}"
    );
    // Web-Baru & Lab-Member1 dibuat member1 sendiri (dulu diusulkan) → tetap miliknya
    assert!(
        m1_left.iter().any(|l| l == "Laptop-Pribadi"),
        "host pribadi member tetap ada"
    );

    // 6. member2 jadi Admin; undang member3
    let acc_m3 = NextcloudAccount {
        server: server.clone(),
        login_name: "member3".into(),
        app_password: "pw-member3".into(),
    };
    let v_m3 = Vault::create(
        dir.join("m3.goshell").to_string_lossy().into(),
        "member3-password-1".into(),
    )
    .unwrap();
    v_m3.set_missing_share_interval(Duration::ZERO);
    let inv3 = v_master
        .clone()
        .team_invite(team.id.clone(), "member3".into(), acc_master.clone())
        .await
        .unwrap();
    v_m3.clone()
        .team_join(inv3.invite_code, acc_m3.clone())
        .await
        .unwrap();
    v_master
        .team_set_member_role(team.id.clone(), "member2".into(), TeamRole::Admin)
        .unwrap();
    v_master
        .clone()
        .team_sync_all(acc_master.clone())
        .await
        .unwrap();
    v_m2.clone().team_sync_all(acc_m2.clone()).await.unwrap();
    v_m3.clone().team_sync_all(acc_m3.clone()).await.unwrap();
    assert_eq!(v_m2.teams()[0].role, TeamRole::Admin);
    assert!(v_m3.hosts().iter().any(|h| h.label == "Prod-API"));

    // Admin menambah snippet ke team: tidak boleh hilang saat sync (bug lama: terhapus oleh data ketua)
    let sn = v_m2
        .upsert_snippet(Snippet {
            id: String::new(),
            label: "Cek disk".into(),
            command: "df -h".into(),
            team_id: None,
            proposed_team_id: None,
            origin: None,
            strip_secrets: false,
            updated_at: 0,
            deleted: false,
        })
        .unwrap();
    v_m2.team_set_record_scope(
        TeamRecordKind::Snippet,
        sn.id.clone(),
        Some(team.id.clone()),
        None,
        false,
    )
    .unwrap();
    // Admin mengeluarkan member3: belum dirotasi di sisi Admin, dieksekusi Ketua
    v_m2.clone()
        .team_remove_member(team.id.clone(), "member3".into(), acc_m2.clone())
        .await
        .unwrap();
    assert_eq!(v_m2.teams()[0].epoch, 2);
    v_m2.clone().team_sync_all(acc_m2.clone()).await.unwrap();
    assert!(
        v_m2.snippets()
            .iter()
            .any(|s| s.label == "Cek disk" && !s.deleted),
        "snippet Admin tidak boleh hilang"
    );
    assert!(
        !v_m2
            .team_members(team.id.clone())
            .iter()
            .any(|m| m.login == "member3"),
        "member3 tidak boleh muncul lagi di sisi Admin walau Ketua belum mengeksekusi"
    );

    let r = v_master
        .clone()
        .team_sync_all(acc_master.clone())
        .await
        .unwrap();
    assert!(
        r.warnings
            .iter()
            .any(|w| w.contains("member3") && w.contains("Admin")),
        "{:?}",
        r.warnings
    );
    assert_eq!(
        v_master.teams()[0].epoch,
        3,
        "Ketua harus merotasi kunci atas permintaan Admin"
    );
    assert!(
        v_master
            .snippets()
            .iter()
            .any(|s| s.label == "Cek disk" && s.team_id.as_deref() == Some(team.id.as_str()))
    );
    v_master
        .clone()
        .team_sync_all(acc_master.clone())
        .await
        .unwrap();

    v_m2.clone().team_sync_all(acc_m2.clone()).await.unwrap();
    assert_eq!(v_m2.teams()[0].epoch, 3);
    assert!(
        v_m2.snippets()
            .iter()
            .any(|s| s.label == "Cek disk" && !s.deleted)
    );
    for _ in 0..3 {
        v_m3.clone().team_sync_all(acc_m3.clone()).await.unwrap();
    }
    assert!(
        v_m3.teams().is_empty(),
        "member3 harus kehilangan akses team"
    );
    assert!(!v_m3.hosts().iter().any(|h| h.label == "Prod-API"));

    // 7. Ketua membubarkan team: aset kembali pribadi, kredensial yang pernah terbagi dilaporkan
    let exposed = v_master
        .clone()
        .team_dissolve(team.id.clone(), acc_master.clone(), false)
        .await
        .unwrap();
    assert!(exposed.iter().any(|s| s.contains("Prod-API")));
    assert!(v_master.teams().is_empty());
    assert!(
        v_master
            .hosts()
            .iter()
            .any(|h| h.label == "Prod-API" && h.team_id.is_none()),
        "aset Ketua tidak boleh hilang"
    );
    assert!(
        v_master
            .snippets()
            .iter()
            .any(|s| s.label == "Cek disk" && s.team_id.is_none())
    );
    for _ in 0..3 {
        v_m2.clone().team_sync_all(acc_m2.clone()).await.unwrap();
    }
    assert!(
        v_m2.teams().is_empty(),
        "Admin juga harus dibersihkan setelah team bubar"
    );
    assert!(!v_m2.hosts().iter().any(|h| h.label == "Prod-API"));
    assert!(
        !v_m2
            .snippets()
            .iter()
            .any(|s| s.label == "Cek disk" && !s.deleted)
    );

    drop((v_master, v_m1, v_m2, v_m3));
    std::fs::remove_dir_all(dir).ok();
}
