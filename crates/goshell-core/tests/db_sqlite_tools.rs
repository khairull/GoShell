//! Tes pembatalan kueri, DDL asli, dan relasi Foreign Key memakai SQLite sementara — tanpa server.
//! (Port dari core Windows: `DbSession::cancel`, `table_ddl`, `foreign_keys`.)

use std::time::Duration;

use goshell_core::{CoreError, DbConnection, DbEngine, DbRelation, DbSession};

fn sqlite_conn(path: &std::path::Path) -> DbConnection {
    DbConnection {
        id: String::new(),
        label: String::new(),
        engine: DbEngine::Sqlite,
        host: String::new(),
        port: 0,
        username: String::new(),
        password: None,
        database: String::new(),
        file_path: path.to_string_lossy().into(),
        tls: false,
        tls_verify: true,
        tls_ca_pem: None,
        ssh_host_id: None,
        color: "#000000".into(),
        team_id: None,
        proposed_team_id: None,
        origin: None,
        strip_secrets: false,
        updated_at: 0,
        deleted: false,
    }
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("goshell-{tag}-{}", uuid_like()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn uuid_like() -> String {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("{}-{n}", std::process::id())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sqlite_cancel_running_query() {
    let dir = temp_dir("cancel");
    let s = DbSession::connect(sqlite_conn(&dir.join("c.sqlite")), None)
        .await
        .unwrap();
    assert!(s.can_cancel());

    // Kueri rekursif yang sangat lama (miliaran langkah) di task lain
    let s2 = s.clone();
    let job = tokio::spawn(async move {
        s2.run("WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 5000000000) SELECT count(*) FROM c".into())
            .await
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!job.is_finished(), "kueri seharusnya masih berjalan");
    assert!(s.cancel().await.unwrap());
    let r = tokio::time::timeout(Duration::from_secs(10), job)
        .await
        .expect("kueri tidak berhenti")
        .unwrap();
    match r {
        Err(CoreError::Db { msg }) => assert_eq!(msg, "Kueri dibatalkan"),
        other => panic!("hasil tak terduga: {other:?}"),
    }

    // Koneksi tetap bisa dipakai sesudahnya, dan galat biasa tidak dilabeli "dibatalkan"
    let ok = s.run("SELECT 1".into()).await.unwrap();
    assert_eq!(ok.rows, vec![vec![Some("1".to_string())]]);
    match s.run("SELECT * FROM tabel_tidak_ada".into()).await {
        Err(CoreError::Db { msg }) => assert_ne!(msg, "Kueri dibatalkan"),
        other => panic!("hasil tak terduga: {other:?}"),
    }
    drop(s);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn sqlite_ddl_and_foreign_keys() {
    let dir = temp_dir("ddl-fk");
    let s = DbSession::connect(sqlite_conn(&dir.join("t.sqlite")), None)
        .await
        .unwrap();
    for sql in [
        "CREATE TABLE kota (id INTEGER PRIMARY KEY, nama TEXT NOT NULL)",
        "CREATE TABLE sekolah (kode TEXT, cabang INTEGER, PRIMARY KEY (kode, cabang))",
        "CREATE TABLE siswa (id INTEGER PRIMARY KEY, kota_id INTEGER REFERENCES kota,          sek_kode TEXT, sek_cabang INTEGER, FOREIGN KEY (sek_kode, sek_cabang) REFERENCES sekolah (kode, cabang))",
        "CREATE INDEX idx_siswa_kota ON siswa (kota_id)",
    ] {
        s.run(sql.into()).await.unwrap();
    }

    // DDL asli dari sqlite_master, diakhiri `;`
    let ddl = s
        .table_ddl("main".into(), "siswa".into())
        .await
        .unwrap()
        .expect("DDL SQLite tersedia");
    assert!(ddl.starts_with("CREATE TABLE siswa"), "{ddl}");
    assert!(ddl.contains("REFERENCES sekolah (kode, cabang)"), "{ddl}");
    assert!(ddl.ends_with(';') && !ddl.ends_with(";;"), "{ddl}");
    assert_eq!(
        s.table_ddl("main".into(), "tidak_ada".into())
            .await
            .unwrap(),
        None
    );

    // FK: referensi tanpa kolom tujuan → kolom PRIMARY KEY; FK komposit → dua baris, constraint sama
    let mut rels = s.foreign_keys("main".into()).await.unwrap();
    rels.sort_by(|a, b| a.from_column.cmp(&b.from_column));
    let pairs: Vec<(&str, &str, &str, &str)> = rels
        .iter()
        .map(|r: &DbRelation| {
            (
                r.from_table.as_str(),
                r.from_column.as_str(),
                r.to_table.as_str(),
                r.to_column.as_str(),
            )
        })
        .collect();
    assert_eq!(
        pairs,
        vec![
            ("siswa", "kota_id", "kota", "id"),
            ("siswa", "sek_cabang", "sekolah", "cabang"),
            ("siswa", "sek_kode", "sekolah", "kode"),
        ]
    );
    let composite: Vec<_> = rels.iter().filter(|r| r.to_table == "sekolah").collect();
    assert_eq!(composite[0].constraint_name, composite[1].constraint_name);
    assert_ne!(rels[0].constraint_name, composite[0].constraint_name);

    // Kueri bantu tidak boleh mengganggu sesi
    let ok = s.run("SELECT count(*) FROM siswa".into()).await.unwrap();
    assert_eq!(ok.rows, vec![vec![Some("0".to_string())]]);
    drop(s);
    let _ = std::fs::remove_dir_all(dir);
}
