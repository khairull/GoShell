//! Sinkron Team tanpa menerapkan aset (`team_sync_run(.., false)`) terhadap Nextcloud tiruan: perubahan hanya
//! dilaporkan, data lokal tetap, dan tidak ada data pihak lain yang hilang selama pembaruan ditunda.
//!
//! Salinan `core/tests/team_tunda.rs` repo Windows (74282ef); hanya path skrip mock dan format rustfmt yang berbeda.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::Arc;
use std::time::Duration;

use goshell_core::{
    Host, NextcloudAccount, Snippet, TeamChangeKind, TeamRecordKind, TeamRole, TeamSyncResult,
    Vault,
};

struct Mock(Child);
impl Drop for Mock {
    fn drop(&mut self) {
        let _ = self.0.kill();
    }
}

fn host(label: &str, ip: &str) -> Host {
    serde_json::from_value(serde_json::json!({
        "id": "", "hostname": ip, "label": label, "tags": [], "color": "#22C55E", "port": 22, "username": "root",
        "auth": "password", "password": "pw", "agent_forwarding": true, "updated_at": 0, "deleted": false
    }))
    .unwrap()
}

fn add_host(v: &Arc<Vault>, team: &str, label: &str, ip: &str) -> Host {
    let h = v.upsert_host(host(label, ip)).unwrap();
    v.team_set_record_scope(
        TeamRecordKind::Host,
        h.id.clone(),
        Some(team.into()),
        None,
        false,
    )
    .unwrap();
    h
}

fn add_snippet(v: &Arc<Vault>, team: &str, label: &str) {
    let s = v
        .upsert_snippet(Snippet {
            id: String::new(),
            label: label.into(),
            command: "uptime".into(),
            team_id: None,
            proposed_team_id: None,
            origin: None,
            strip_secrets: false,
            updated_at: 0,
            deleted: false,
        })
        .unwrap();
    v.team_set_record_scope(
        TeamRecordKind::Snippet,
        s.id,
        Some(team.into()),
        None,
        false,
    )
    .unwrap();
}

fn has_host(v: &Vault, label: &str) -> bool {
    v.hosts().iter().any(|h| h.label == label)
}
fn has_snip(v: &Vault, label: &str) -> bool {
    v.snippets().iter().any(|s| s.label == label)
}

async fn sync(v: &Arc<Vault>, a: &NextcloudAccount, apply: bool) -> TeamSyncResult {
    v.clone().team_sync_run(a.clone(), apply).await.unwrap()
}

/// Perubahan yang dilaporkan, mis. `["+Web", "~DB", "-Lama"]`.
fn summary(r: &TeamSyncResult) -> Vec<String> {
    let mut out: Vec<String> = r
        .changes
        .iter()
        .flat_map(|c| &c.items)
        .map(|i| {
            format!(
                "{}{}",
                match i.change {
                    TeamChangeKind::Added => "+",
                    TeamChangeKind::Updated => "~",
                    TeamChangeKind::Removed => "-",
                },
                i.label
            )
        })
        .collect();
    out.sort();
    out
}

/// Isi semua berkas bernama `name` di server (tiap unggahan memakai nonce acak, jadi isinya pasti berbeda).
fn server_files(dir: &Path, name: &str) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(server_files(&p, name));
        } else if p.file_name().is_some_and(|n| n == name) {
            out.push((p.clone(), std::fs::read(&p).unwrap()));
        }
    }
    out.sort();
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn team_tunda_tanpa_kehilangan_data() {
    let Some(python) = ["python", "python3"].into_iter().find(|p| {
        Command::new(p)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }) else {
        eprintln!("Python tidak ada — tes dilewati");
        return;
    };
    let dir = std::env::temp_dir().join(format!("goshell-tunda-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let store = dir.join("server");
    let _mock = Mock(
        Command::new(python)
            .arg(
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../scripts/test-nextcloud-mock.py"),
            )
            .arg(port.to_string())
            .arg(&store)
            .arg(dir.join("mock.log"))
            .spawn()
            .expect("jalankan mock"),
    );
    let server = format!("http://127.0.0.1:{port}");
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
    assert!(ready, "mock Nextcloud tidak siap dalam 30 detik");
    let acc = |u: &str| NextcloudAccount {
        server: server.clone(),
        login_name: u.into(),
        app_password: format!("pw-{u}"),
    };
    let vault = |u: &str| {
        Vault::create(
            dir.join(format!("{u}.goshell")).to_string_lossy().into(),
            format!("{u}-password-1"),
        )
        .unwrap()
    };
    let (ka, aa, ma, xa) = (
        acc("master"),
        acc("member1"),
        acc("member2"),
        acc("member3"),
    );
    let (ketua, admin, anggota, lain) = (
        vault("master"),
        vault("member1"),
        vault("member2"),
        vault("member3"),
    );
    for v in [&anggota, &lain] {
        v.set_missing_share_interval(std::time::Duration::ZERO); // pencabutan diuji tanpa jeda
    }

    let team = ketua
        .clone()
        .team_create("Tim".into(), ka.clone())
        .await
        .unwrap()
        .id;
    add_host(&ketua, &team, "Web", "10.0.0.1");
    sync(&ketua, &ka, false).await;
    for (v, a) in [(&admin, &aa), (&anggota, &ma), (&lain, &xa)] {
        let inv = ketua
            .clone()
            .team_invite(team.clone(), a.login_name.clone(), ka.clone())
            .await
            .unwrap();
        v.clone()
            .team_join(inv.invite_code, a.clone())
            .await
            .unwrap();
    }
    sync(&ketua, &ka, false).await;

    // 1. Kenaikan menjadi Admin menunggu aset diterapkan; data lokal tidak berubah selama ditunda
    let h2 = add_host(&ketua, &team, "DB", "10.0.0.2");
    ketua
        .team_set_member_role(team.clone(), "member1".into(), TeamRole::Admin)
        .unwrap();
    assert!(
        sync(&ketua, &ka, false).await.changes.is_empty(),
        "perubahan Ketua sendiri bukan pembaruan"
    );
    let r = sync(&admin, &aa, false).await;
    assert_eq!(summary(&r), ["+DB"]);
    assert!(!has_host(&admin, "DB"));
    assert_eq!(admin.teams()[0].role, TeamRole::Member);
    assert_eq!(
        sync(&admin, &aa, false).await.changes[0].fingerprint,
        r.changes[0].fingerprint,
        "sidik jari tetap selama tidak ada yang baru"
    );
    let r = sync(&admin, &aa, true).await;
    assert!(r.applied && r.report.local_changed && summary(&r) == ["+DB"]);
    assert_eq!(admin.teams()[0].role, TeamRole::Admin);
    assert!(
        sync(&admin, &aa, false).await.changes.is_empty(),
        "sudah diterapkan → tidak dilaporkan lagi"
    );
    let r = sync(&anggota, &ma, false).await;
    assert_eq!(summary(&r), ["+DB"]);

    // Sinkron berulang tanpa perubahan: tidak ada laporan maupun unggahan ulang
    sync(&anggota, &ma, true).await;
    sync(&ketua, &ka, false).await;
    sync(&admin, &aa, false).await;
    let snap = |n: &str| server_files(&store, n);
    let before = (snap("data.goshell"), snap("member.goshell"));
    for _ in 0..3 {
        for (v, a) in [(&ketua, &ka), (&admin, &aa), (&anggota, &ma)] {
            for apply in [false, true] {
                let r = sync(v, a, apply).await;
                assert!(
                    r.changes.is_empty() && !r.report.local_changed,
                    "{}: {r:?}",
                    a.login_name
                );
            }
        }
    }
    assert!(
        before == (snap("data.goshell"), snap("member.goshell")),
        "tidak boleh ada unggahan ulang"
    );
    assert!(
        ketua.hosts().iter().all(|h| h.agent_forwarding),
        "setelan agent milik Ketua tetap"
    );

    // 2. Admin menunda host baru Ketua, lalu mengirim snippet: host itu tidak boleh terhapus di pihak lain
    add_host(&ketua, &team, "Cache", "10.0.0.3");
    sync(&ketua, &ka, false).await;
    assert_eq!(summary(&sync(&admin, &aa, false).await), ["+Cache"]);
    add_snippet(&admin, &team, "Cek");
    assert_eq!(summary(&sync(&admin, &aa, false).await), ["+Cache"]);
    assert!(!has_host(&admin, "Cache") && has_snip(&admin, "Cek"));
    // Ketua menunda juga: snippet Admin tetap sampai ke anggota, Ketua tidak kehilangan host-nya
    let r = sync(&ketua, &ka, false).await;
    assert_eq!(summary(&r), ["+Cek"]);
    assert!(r.changes[0].from_admin && !has_snip(&ketua, "Cek") && has_host(&ketua, "Cache"));
    sync(&anggota, &ma, true).await;
    assert!(has_snip(&anggota, "Cek") && has_host(&anggota, "Cache"));

    // Edit & hapus terlihat sebagai jenis perubahan yang benar
    ketua
        .upsert_host(Host {
            label: "Web-2".into(),
            ..ketua
                .hosts()
                .into_iter()
                .find(|h| h.label == "Web")
                .unwrap()
        })
        .unwrap();
    ketua.delete_host(h2.id.clone()).unwrap();
    sync(&ketua, &ka, false).await;
    assert_eq!(
        summary(&sync(&anggota, &ma, false).await),
        ["-DB", "~Web-2"]
    );
    assert!(has_host(&anggota, "Web") && has_host(&anggota, "DB"));

    // 3. Paket Admin tidak terjangkau sebelum Ketua menerapkannya, lalu Ketua menerbitkan hal lain
    let outbox: Vec<_> = snap("member.goshell").into_iter().collect();
    for (p, _) in &outbox {
        std::fs::remove_file(p).unwrap();
    }
    add_host(&ketua, &team, "Log", "10.0.0.4");
    assert_eq!(summary(&sync(&ketua, &ka, false).await), ["+Cek"]);
    sync(&lain, &xa, true).await;
    assert!(
        has_snip(&lain, "Cek") && has_host(&lain, "Log"),
        "snippet Admin tidak boleh hilang dari paket"
    );
    let r = sync(&admin, &aa, false).await;
    assert!(
        has_snip(&admin, "Cek") && !summary(&r).iter().any(|s| s.contains("Cek")),
        "{:?}",
        summary(&r)
    );

    // 4. Ketua mengeluarkan anggota (rotasi kunci) selagi pembaruan Admin belum diterapkan
    ketua
        .clone()
        .team_remove_member(team.clone(), "member3".into(), ka.clone())
        .await
        .unwrap();
    let r = sync(&anggota, &ma, true).await;
    assert!(
        r.report.revoked_teams.is_empty() && has_snip(&anggota, "Cek") && has_host(&anggota, "Log")
    );

    // 5. Ketua menerapkan: isi lengkap, laporan berhenti, dan kembali tenang
    let r = sync(&ketua, &ka, true).await;
    assert!(
        summary(&r).is_empty() || summary(&r) == ["+Cek"],
        "{:?}",
        summary(&r)
    );
    assert!(
        has_snip(&ketua, "Cek"),
        "pembaruan Admin yang tertunda harus bisa diterapkan"
    );
    sync(&admin, &aa, true).await;
    sync(&ketua, &ka, true).await;
    sync(&admin, &aa, true).await;
    assert!(
        has_host(&admin, "Log")
            && has_host(&admin, "Cache")
            && has_host(&admin, "Web-2")
            && !has_host(&admin, "DB")
    );
    let before = (snap("data.goshell"), snap("member.goshell"));
    for (v, a) in [(&ketua, &ka), (&admin, &aa), (&ketua, &ka), (&admin, &aa)] {
        let r = sync(v, a, false).await;
        assert!(
            r.changes.is_empty() && !r.report.local_changed,
            "{}: {r:?}",
            a.login_name
        );
    }
    assert!(before == (snap("data.goshell"), snap("member.goshell")));

    // 6. Pencabutan akses tetap berjalan walau aset ditunda
    // Diuji tanpa menunggu jeda antarhitungan share yang hilang
    lain.set_missing_share_interval(std::time::Duration::ZERO);
    anggota.set_missing_share_interval(std::time::Duration::ZERO);
    let mut revoked = Vec::new();
    for _ in 0..3 {
        revoked = sync(&lain, &xa, false).await.report.revoked_teams;
    }
    assert_eq!(revoked, ["Tim"]);
    assert!(lain.teams().is_empty() && !has_host(&lain, "Log"));

    // 7. Dua team: hanya yang dipilih yang diterapkan, dan team yang gagal tidak mengganggu team lain
    let before: Vec<PathBuf> = snap("data.goshell").into_iter().map(|(p, _)| p).collect();
    let team2 = ketua
        .clone()
        .team_create("Tim Dua".into(), ka.clone())
        .await
        .unwrap()
        .id;
    add_host(&ketua, &team2, "Dua", "10.0.0.5");
    sync(&ketua, &ka, true).await;
    for (v, a) in [(&admin, &aa), (&anggota, &ma)] {
        let inv = ketua
            .clone()
            .team_invite(team2.clone(), a.login_name.clone(), ka.clone())
            .await
            .unwrap();
        v.clone()
            .team_join(inv.invite_code, a.clone())
            .await
            .unwrap();
    }
    sync(&ketua, &ka, true).await;
    for (v, a) in [(&admin, &aa), (&anggota, &ma)] {
        sync(v, a, true).await;
        assert!(has_host(v, "Log") && has_host(v, "Dua"));
    }
    // Hanya team yang dipilih yang diterapkan; team lain tetap menunggu dan tetap dilaporkan
    add_host(&ketua, &team, "Satu-baru", "10.0.0.6");
    add_host(&ketua, &team2, "Dua-baru", "10.0.0.7");
    sync(&ketua, &ka, true).await;
    let r = anggota
        .clone()
        .team_sync_apply_only(ma.clone(), vec![team2.clone()])
        .await
        .unwrap();
    assert!(!r.applied && r.report.local_changed);
    assert_eq!(summary(&r), ["+Dua-baru", "+Satu-baru"]);
    assert!(has_host(&anggota, "Dua-baru") && !has_host(&anggota, "Satu-baru"));
    assert_eq!(summary(&sync(&anggota, &ma, false).await), ["+Satu-baru"]);
    sync(&anggota, &ma, true).await;
    assert!(has_host(&anggota, "Satu-baru"));

    // Team pertama rusak: team kedua (sesudahnya) tetap jalan, yang gagal dilaporkan, tidak ada data yang hilang
    let berkas = |baru: bool| {
        snap("data.goshell")
            .into_iter()
            .find(|(p, _)| before.contains(p) != baru)
            .unwrap()
    };
    add_host(&ketua, &team2, "Dua-lagi", "10.0.0.8");
    sync(&ketua, &ka, true).await;
    let (f1, isi1) = berkas(false);
    std::fs::write(&f1, b"rusak").unwrap();
    let r = sync(&anggota, &ma, true).await;
    assert_eq!(r.failed_teams, [team.clone()]);
    assert!(
        r.report
            .warnings
            .iter()
            .any(|w| w.starts_with("Team Tim: ")),
        "{:?}",
        r.report.warnings
    );
    assert_eq!(summary(&r), ["+Dua-lagi"]);
    assert!(has_host(&anggota, "Dua-lagi") && has_host(&anggota, "Satu-baru"));
    // Keduanya rusak: tidak ada yang bisa dilaporkan → galat
    let (f2, isi2) = berkas(true);
    std::fs::write(&f2, b"rusak").unwrap();
    assert!(
        anggota
            .clone()
            .team_sync_run(ma.clone(), true)
            .await
            .is_err()
    );
    std::fs::write(&f1, isi1).unwrap();
    std::fs::write(&f2, isi2).unwrap();
    assert!(sync(&anggota, &ma, true).await.failed_teams.is_empty());

    // Aset sudah diterapkan, lalu unggahan usulan gagal: pembaruannya tetap dilaporkan supaya tidak terus dianggap menunggu
    add_host(&ketua, &team2, "Dua-akhir", "10.0.0.9");
    sync(&ketua, &ka, true).await;
    let usul = anggota.upsert_host(host("Usul", "10.0.0.10")).unwrap();
    anggota
        .team_set_record_scope(
            TeamRecordKind::Host,
            usul.id,
            None,
            Some(team2.clone()),
            false,
        )
        .unwrap();
    let outbox: Vec<PathBuf> = snap("join.json")
        .into_iter()
        .filter(|(p, _)| {
            p.to_string_lossy()
                .contains(&format!("goshell-out-{}", &team2[..8]))
        })
        .map(|(p, _)| p.with_file_name("member.goshell"))
        .collect();
    assert!(!outbox.is_empty());
    for p in &outbox {
        std::fs::create_dir(p).unwrap(); // PUT ke jalur berupa folder ditolak
    }
    let r = sync(&anggota, &ma, true).await;
    assert_eq!(
        (summary(&r), &r.failed_teams),
        (vec!["+Dua-akhir".to_string()], &vec![team2.clone()]),
        "{r:?}"
    );
    assert!(has_host(&anggota, "Dua-akhir"));
    for p in &outbox {
        std::fs::remove_dir(p).unwrap();
    }
    assert!(sync(&anggota, &ma, true).await.failed_teams.is_empty());

    // Akses ke team pertama dicabut selagi team kedua gagal: pencabutan tetap dilaporkan, tepat sekali
    ketua
        .clone()
        .team_remove_member(team.clone(), "member2".into(), ka.clone())
        .await
        .unwrap();
    let (f2, isi2) = berkas(true);
    std::fs::write(&f2, b"rusak").unwrap();
    let mut r = sync(&anggota, &ma, false).await;
    for _ in 0..2 {
        assert!(r.report.revoked_teams.is_empty() && has_host(&anggota, "Log"));
        assert_eq!(
            r.failed_teams,
            [team.clone(), team2.clone()],
            "share yang belum ditemukan bukan sinkron yang berhasil"
        );
        r = sync(&anggota, &ma, false).await;
    }
    assert_eq!(
        (r.report.revoked_teams, r.failed_teams),
        (vec!["Tim".to_string()], vec![team2.clone()])
    );
    assert!(!has_host(&anggota, "Log") && has_host(&anggota, "Dua"));
    std::fs::write(&f2, isi2).unwrap();
    let r = sync(&anggota, &ma, false).await;
    assert!(r.report.revoked_teams.is_empty() && r.failed_teams.is_empty());

    drop((ketua, admin, anggota, lain));
    std::fs::remove_dir_all(dir).ok();
}
