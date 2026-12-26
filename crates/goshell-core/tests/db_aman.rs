//! Database: perubahan data harus utuh (semua tersimpan atau tidak sama sekali), dump harus bisa dipulihkan persis,
//! dan data biner tidak boleh rusak. SQLite selalu diuji; server sungguhan bila variabel lingkungannya diisi port:
//! GOSHELL_TEST_PG, GOSHELL_TEST_MYSQL, GOSHELL_TEST_MARIADB, GOSHELL_TEST_REDIS (lihat scripts/test-db.sh).

use std::sync::Arc;

use goshell_core::{CoreError, DbConnection, DbEngine, DbFilter, DbSession, QueryResult};

fn conn(engine: DbEngine, port: u16, user: &str, db: &str) -> DbConnection {
    DbConnection {
        id: String::new(),
        label: "uji".into(),
        engine,
        host: "127.0.0.1".into(),
        port,
        username: user.into(),
        password: Some("rahasia".into()),
        database: db.into(),
        file_path: String::new(),
        tls: false,
        tls_verify: true,
        tls_ca_pem: None,
        ssh_host_id: None,
        color: String::new(),
        team_id: None,
        proposed_team_id: None,
        origin: None,
        strip_secrets: false,
        updated_at: 0,
        deleted: false,
    }
}

/// Folder sementara yang terhapus sendiri di akhir tes.
struct Sementara(std::path::PathBuf);

impl Sementara {
    fn baru() -> Self {
        let d = std::env::temp_dir().join(format!("goshell-db-aman-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }
}

impl Drop for Sementara {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn sqlite(dir: &Sementara, nama: &str) -> Arc<DbSession> {
    let mut c = conn(DbEngine::Sqlite, 0, "", "");
    c.file_path = dir.0.join(nama).to_string_lossy().into();
    DbSession::connect(c, None).await.unwrap()
}

/// Sesi ke server sungguhan, atau None bila variabel lingkungannya kosong.
async fn server(var: &str, engine: DbEngine, user: &str, db: &str) -> Option<Arc<DbSession>> {
    let Some(port) = std::env::var(var).ok().and_then(|p| p.parse().ok()) else {
        eprintln!("lewati {engine:?}: {var} kosong");
        return None;
    };
    Some(
        DbSession::connect(conn(engine, port, user, db), None)
            .await
            .unwrap_or_else(|e| panic!("{engine:?}: {e}")),
    )
}

fn pesan<T: std::fmt::Debug>(r: Result<T, CoreError>) -> String {
    match r {
        Err(CoreError::Db { msg }) => msg,
        r => panic!("seharusnya ditolak: {r:?}"),
    }
}

async fn satu(s: &DbSession, sql: &str) -> String {
    let r = s
        .run(sql.into())
        .await
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
    r.rows
        .iter()
        .map(|b| {
            b.iter()
                .map(|v| v.as_deref().unwrap_or("NULL"))
                .collect::<Vec<_>>()
                .join("|")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn kolom(r: &QueryResult, nama: &str) -> Vec<String> {
    let i = r
        .columns
        .iter()
        .position(|c| c == nama)
        .unwrap_or_else(|| panic!("tidak ada kolom {nama}: {:?}", r.columns));
    r.rows
        .iter()
        .map(|b| b[i].clone().unwrap_or_default())
        .collect()
}

/// Perubahan dari tabel hasil: utuh, tepat satu baris, dan tidak mengganggu transaksi yang sedang dibuka pengguna.
async fn perubahan_utuh(s: &DbSession, tabel: &str) {
    let q = |n: &str| {
        s.preview_sql(String::new(), n.into(), 1)
            .split("FROM ")
            .nth(1)
            .unwrap()
            .split(' ')
            .next()
            .unwrap()
            .to_string()
    };
    let t = q(tabel);
    s.run(format!(
        "CREATE TABLE {t} (id int primary key, nama varchar(50))"
    ))
    .await
    .unwrap();
    s.run(format!(
        "INSERT INTO {t} VALUES (1, 'a'), (2, 'b'), (3, 'b')"
    ))
    .await
    .unwrap();
    let isi = format!("SELECT id, nama FROM {t} ORDER BY id");
    let awal = "1|a\n2|b\n3|b";

    let r = s
        .run_atomic(
            vec![
                format!("UPDATE {t} SET nama = 'x' WHERE id = 1;"),
                format!("DELETE FROM {t} WHERE id = 3;"),
            ],
            true,
        )
        .await
        .unwrap();
    assert_eq!((r.affected, r.in_transaction), (vec![1, 1], false));
    assert_eq!(satu(s, &isi).await, "1|x\n2|b");
    s.run_atomic(
        vec![
            format!("UPDATE {t} SET nama = 'a' WHERE id = 1;"),
            format!("INSERT INTO {t} VALUES (3, 'b');"),
        ],
        true,
    )
    .await
    .unwrap();
    assert_eq!(satu(s, &isi).await, awal);

    // Nilai yang sama tetap dihitung cocok (MySQL melaporkan 0 baris berubah)
    assert_eq!(
        s.run_atomic(
            vec![format!("UPDATE {t} SET nama = 'a' WHERE id = 1;")],
            true
        )
        .await
        .unwrap()
        .affected,
        vec![1]
    );
    // Baris yang sudah hilang, baris kembar, dan pernyataan yang salah: semuanya ditarik kembali
    for (rusak, alasan) in [
        (
            format!("UPDATE {t} SET nama = 'y' WHERE id = 99;"),
            "tidak ditemukan lagi",
        ),
        (format!("DELETE FROM {t} WHERE nama = 'b';"), "2 baris"),
        (
            format!("INSERT INTO {t} VALUES (1, 'dobel');"),
            "ke-2 dari 2",
        ),
    ] {
        let p = pesan(
            s.run_atomic(
                vec![format!("UPDATE {t} SET nama = 'x' WHERE id = 1;"), rusak],
                true,
            )
            .await,
        );
        assert!(
            p.contains(alasan) && p.contains("tidak ada yang disimpan"),
            "{p}"
        );
        assert_eq!(satu(s, &isi).await, awal, "{alasan}");
    }

    // Pengguna sedang membuka transaksi sendiri: perubahan ikut di dalamnya, tidak di-COMMIT diam-diam
    s.run("BEGIN".into()).await.unwrap();
    s.run(format!(
        "UPDATE {t} SET nama = 'milik pengguna' WHERE id = 2"
    ))
    .await
    .unwrap();
    assert!(
        s.run_atomic(
            vec![format!("UPDATE {t} SET nama = 'x' WHERE id = 1;")],
            true
        )
        .await
        .unwrap()
        .in_transaction
    );
    pesan(
        s.run_atomic(
            vec![
                format!("DELETE FROM {t} WHERE id = 3;"),
                format!("DELETE FROM {t} WHERE id = 99;"),
            ],
            true,
        )
        .await,
    );
    assert_eq!(
        satu(s, &isi).await,
        "1|x\n2|milik pengguna\n3|b",
        "hanya bagian yang gagal yang ditarik"
    );
    s.run("ROLLBACK".into()).await.unwrap();
    assert_eq!(satu(s, &isi).await, awal);
    s.run(format!("DROP TABLE {t}")).await.unwrap();
}

/// Pulihkan isi `tabel` dari DDL + literal ke `tujuan`, seperti yang dilakukan SQL Dump.
async fn pulihkan(asal: &DbSession, skema: &str, tabel: &[&str], tujuan: &DbSession, awal: &str) {
    let mut sql = awal.to_string();
    let mut akhir = String::new();
    for t in tabel {
        let d = asal.dump_ddl(skema.into(), (*t).into()).await.unwrap();
        sql += &format!("{}\n", d.create);
        akhir += &format!("{}\n", d.after);
        if !d.data {
            continue;
        }
        let k = asal.columns(skema.into(), (*t).into()).await.unwrap();
        let ekstra = if k.columns.iter().any(|c| c == "Ekstra") {
            kolom(&k, "Ekstra")
        } else {
            vec![]
        };
        let q = asal.preview_sql(skema.into(), (*t).into(), 1);
        let q = &q["SELECT * FROM ".len()..q.rfind(" LIMIT").unwrap()];
        let isi = asal
            .run_literals(format!("SELECT * FROM {q}"))
            .await
            .unwrap();
        let ikut: Vec<usize> = (0..isi.columns.len())
            .filter(|i| {
                !ekstra
                    .get(*i)
                    .is_some_and(|e| e.to_lowercase().contains("generated"))
            })
            .collect();
        let kutip = if q.starts_with('`') { '`' } else { '"' };
        let nama = ikut
            .iter()
            .map(|i| format!("{kutip}{}{kutip}", isi.columns[*i]))
            .collect::<Vec<_>>()
            .join(", ");
        let sistem = if ekstra.iter().any(|e| e.starts_with("identity")) {
            " OVERRIDING SYSTEM VALUE"
        } else {
            ""
        };
        for b in &isi.rows {
            let nilai = ikut
                .iter()
                .map(|i| b[*i].clone().unwrap())
                .collect::<Vec<_>>()
                .join(", ");
            sql += &format!("INSERT INTO {q} ({nama}){sistem} VALUES ({nilai});\n");
        }
    }
    // Seperti penulis dump di aplikasi: relasi PostgreSQL ditulis setelah partisi dan indeks lengkap
    let (relasi, lain): (Vec<&str>, Vec<&str>) = akhir
        .lines()
        .partition(|l| l.starts_with("ALTER TABLE ") && l.contains(" FOREIGN KEY "));
    sql += &format!("{}\n{}\n", lain.join("\n"), relasi.join("\n"));
    if let Err(e) = tujuan.run(sql.clone()).await {
        panic!("dump tidak bisa dipulihkan: {e}\n{sql}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sqlite_utuh() {
    let dir = Sementara::baru();
    let s = sqlite(&dir, "a.db").await;
    perubahan_utuh(&s, "ta\"bel").await;

    // Beberapa pernyataan sekaligus (berkas .sql), hasil dari yang terakhir mengembalikan kolom
    let r = s.run("CREATE TABLE b (x int);\n-- catatan; dengan titik koma\nINSERT INTO b VALUES (1), (2);\nSELECT count(*) AS n FROM b;".into()).await.unwrap();
    assert_eq!(
        (r.columns, r.rows),
        (vec!["n".to_string()], vec![vec![Some("2".into())]])
    );
    assert_eq!(
        s.run("DELETE FROM b;".into()).await.unwrap().affected,
        Some(2)
    );

    s.run("CREATE TABLE induk (kode text, tahun int, luas real, foto blob, PRIMARY KEY (kode, tahun));
           CREATE TABLE anak (id integer primary key, kode text, tahun int, n int, dua int GENERATED ALWAYS AS (n * 2),
             FOREIGN KEY (kode, tahun) REFERENCES induk);
           CREATE INDEX anak_n ON anak (n);
           CREATE TRIGGER anak_t AFTER INSERT ON anak BEGIN UPDATE anak SET n = n WHERE id = new.id; END;
           CREATE VIEW v AS SELECT kode FROM induk;
           INSERT INTO induk VALUES ('it''s', 1, 1.0, X'00FF41'), ('b' || char(0) || 'c', 2, 1e300 * 1e10, NULL), ('', 3, 0.1, X'');
           INSERT INTO anak (kode, tahun, n) VALUES ('it''s', 1, 21);".into()).await.unwrap();
    let k = s.columns("main".into(), "induk".into()).await.unwrap();
    assert_eq!(kolom(&k, "Kunci"), ["PRI", "PRI", "", ""]);
    assert_eq!(
        kolom(
            &s.columns("main".into(), "anak".into()).await.unwrap(),
            "Ekstra"
        ),
        ["", "", "", "", "generated"]
    );
    // Foreign key tanpa nama kolom tujuan menunjuk primary key tabel tujuan
    let fk = s.foreign_keys("main".into()).await.unwrap();
    assert_eq!(
        fk.iter()
            .map(|f| format!(
                "{}.{}>{}.{}",
                f.from_table, f.from_column, f.to_table, f.to_column
            ))
            .collect::<Vec<_>>(),
        ["anak.kode>induk.kode", "anak.tahun>induk.tahun"]
    );

    let t = sqlite(&dir, "pulih.db").await;
    pulihkan(
        &s,
        "main",
        &["induk", "anak", "v"],
        &t,
        "PRAGMA foreign_keys = OFF;\n",
    )
    .await;
    for sql in [
        "SELECT hex(kode), tahun, typeof(luas), luas, hex(foto), typeof(foto) FROM induk ORDER BY tahun",
        "SELECT * FROM anak",
        "SELECT hex(kode) FROM v",
        "SELECT type, name, sql FROM sqlite_master ORDER BY name",
    ] {
        let asli = satu(&s, sql).await;
        assert_eq!(
            satu(&t, sql).await,
            asli.lines()
                .filter(|l| !l.starts_with("table|b|"))
                .collect::<Vec<_>>()
                .join("\n"),
            "{sql}"
        );
    }

    // Urutan tetap berlaku saat hasil disaring
    s.run(
        "CREATE TABLE u (id int, n int); INSERT INTO u VALUES (1, 5), (2, 9), (3, 7), (4, 1)"
            .into(),
    )
    .await
    .unwrap();
    let f = vec![DbFilter {
        column: "n".into(),
        op: ">".into(),
        value: "1".into(),
    }];
    let r = s
        .rows(
            "main".into(),
            "u".into(),
            f,
            false,
            vec!["n".into()],
            true,
            2,
            0,
        )
        .await
        .unwrap();
    assert_eq!(kolom(&r, "id"), ["2", "3"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn postgresql() {
    let Some(s) = server(
        "GOSHELL_TEST_PG",
        DbEngine::Postgres,
        "postgres",
        "postgres",
    )
    .await
    else {
        return;
    };
    s.run("DROP DATABASE IF EXISTS goshell_uji".into())
        .await
        .unwrap();
    s.run("CREATE DATABASE goshell_uji".into()).await.unwrap();
    let port = std::env::var("GOSHELL_TEST_PG").unwrap().parse().unwrap();
    let s = DbSession::connect(
        conn(DbEngine::Postgres, port, "postgres", "goshell_uji"),
        None,
    )
    .await
    .unwrap();
    perubahan_utuh(&s, "ta\"bel").await;

    // Pesan server lengkap dengan rinciannya
    s.run("CREATE TABLE kunci (id int primary key); INSERT INTO kunci VALUES (1)".into())
        .await
        .unwrap();
    let p = pesan(s.run("INSERT INTO kunci VALUES (1)".into()).await);
    assert!(p.contains("duplicate key") && p.contains("(id)=(1)"), "{p}");
    // Lebih dari 5.000 baris: dipotong, dan koneksi tetap sinkron
    let r = s
        .run("SELECT g FROM generate_series(1, 20000) g".into())
        .await
        .unwrap();
    assert_eq!((r.rows.len(), r.truncated), (5000, true));
    assert_eq!(satu(&s, "SELECT 1").await, "1");

    s.run("CREATE SCHEMA gudang;
        CREATE TYPE gudang.warna AS ENUM ('merah', 'biru''s');
        CREATE TABLE gudang.induk (id serial, kode varchar(9) NOT NULL DEFAULT 'x', harga numeric(10,2) CHECK (harga > 0), tag text[], warna gudang.warna,
          foto bytea, waktu timestamptz, PRIMARY KEY (id), UNIQUE (kode));
        CREATE INDEX induk_harga ON gudang.induk (harga DESC) WHERE harga > 1;
        CREATE TABLE gudang.\"Anak Kecil\" (no int GENERATED ALWAYS AS IDENTITY PRIMARY KEY, induk int REFERENCES gudang.induk ON DELETE CASCADE, n int,
          dua int GENERATED ALWAYS AS (n * 2) STORED);
        CREATE TABLE gudang.log (hari date NOT NULL, isi text) PARTITION BY RANGE (hari);
        CREATE TABLE gudang.log_2026 PARTITION OF gudang.log FOR VALUES FROM ('2026-01-01') TO ('2027-01-01');
        CREATE TABLE gudang.pesanan (id int, thn int, PRIMARY KEY (id, thn)) PARTITION BY LIST (thn);
        CREATE INDEX pesanan_thn ON gudang.pesanan (thn);
        CREATE TABLE gudang.pesanan_1 PARTITION OF gudang.pesanan FOR VALUES IN (1);
        CREATE TABLE gudang.pesanan_2 PARTITION OF gudang.pesanan FOR VALUES IN (2);
        CREATE TABLE gudang.barang (id int, thn int, FOREIGN KEY (id, thn) REFERENCES gudang.pesanan);
        INSERT INTO gudang.pesanan VALUES (1, 1), (2, 2);
        INSERT INTO gudang.barang VALUES (1, 1), (2, 2);
        CREATE VIEW gudang.ringkas AS SELECT count(*) AS n FROM gudang.induk;
        INSERT INTO gudang.induk (kode, harga, tag, warna, foto, waktu) VALUES
          ('it''s', 1.5, '{a,\"b c\",NULL}', 'biru''s', '\\x00ff5c27', '2026-12-25 10:00+08'), ('\\n', NULL, NULL, NULL, '', NULL);
        INSERT INTO gudang.\"Anak Kecil\" (induk, n) VALUES (1, 21);
        INSERT INTO gudang.log VALUES ('2026-05-05', 'halo')".into()).await.unwrap();
    let k = s.columns("gudang".into(), "induk".into()).await.unwrap();
    assert_eq!(
        kolom(&k, "Tipe"),
        [
            "integer",
            "character varying(9)",
            "numeric(10,2)",
            "text[]",
            "gudang.warna",
            "bytea",
            "timestamp with time zone"
        ]
    );
    assert_eq!(kolom(&k, "Kunci"), ["PRI", "", "", "", "", "", ""]);
    let k = s
        .columns("gudang".into(), "Anak Kecil".into())
        .await
        .unwrap();
    assert_eq!(
        kolom(&k, "Ekstra"),
        ["identity always", "", "", "generated"]
    );
    let fk = s.foreign_keys("goshell_uji".into()).await.unwrap();
    assert_eq!(
        fk.iter()
            .map(|f| format!(
                "{}.{}>{}.{}",
                f.from_table, f.from_column, f.to_table, f.to_column
            ))
            .filter(|f| f.starts_with("Anak"))
            .collect::<Vec<_>>(),
        ["Anak Kecil.induk>induk.id"]
    );

    let semua = [
        "Anak Kecil",
        "barang",
        "induk",
        "log",
        "log_2026",
        "pesanan",
        "pesanan_1",
        "pesanan_2",
        "ringkas",
    ];
    let periksa = [
        "SELECT id, kode, harga, tag, warna, foto, waktu FROM gudang.induk ORDER BY id",
        "SELECT * FROM gudang.\"Anak Kecil\"",
        "SELECT tableoid::regclass, * FROM gudang.log",
        "SELECT * FROM gudang.ringkas",
        "SELECT indexdef FROM pg_indexes WHERE schemaname = 'gudang' ORDER BY 1",
        "SELECT conname, pg_get_constraintdef(oid) FROM pg_constraint WHERE connamespace = 'gudang'::regnamespace AND contype <> 'n' ORDER BY 1, 2",
        "INSERT INTO gudang.induk (harga) VALUES (3) RETURNING id",
        "INSERT INTO gudang.\"Anak Kecil\" (n) VALUES (3) RETURNING no",
    ];
    let mut asli = vec![];
    // Dump diambil lebih dulu, lalu skemanya dihapus dan dipulihkan di database yang sama
    let tujuan = DbSession::connect(
        conn(DbEngine::Postgres, port, "postgres", "goshell_uji"),
        None,
    )
    .await
    .unwrap();
    tujuan
        .run("DROP DATABASE IF EXISTS goshell_pulih".into())
        .await
        .unwrap();
    tujuan
        .run("CREATE DATABASE goshell_pulih".into())
        .await
        .unwrap();
    let tujuan = DbSession::connect(
        conn(DbEngine::Postgres, port, "postgres", "goshell_pulih"),
        None,
    )
    .await
    .unwrap();
    pulihkan(&s, "gudang", &semua, &tujuan, "CREATE SCHEMA gudang;\n").await;
    for sql in periksa {
        asli.push(satu(&s, sql).await);
    }
    for (sql, a) in periksa.iter().zip(&asli) {
        assert_eq!(&satu(&tujuan, sql).await, a, "{sql}");
    }
}

async fn mysql(var: &str, engine: DbEngine) {
    let Some(s) = server(var, engine, "root", "").await else {
        return;
    };
    s.run("DROP DATABASE IF EXISTS `goshell uji`; CREATE DATABASE `goshell uji`; DROP DATABASE IF EXISTS pulih; CREATE DATABASE pulih".into()).await.unwrap();
    assert!(s.use_database("goshell uji".into()).await.unwrap());
    perubahan_utuh(&s, "ta`bel").await;

    // MyISAM tidak mengenal transaksi: pengguna diberi tahu bahwa sebagian sudah tersimpan
    s.run(
        "CREATE TABLE lama (id int primary key) ENGINE=MyISAM; INSERT INTO lama VALUES (1), (2)"
            .into(),
    )
    .await
    .unwrap();
    let p = pesan(
        s.run_atomic(
            vec![
                "DELETE FROM lama WHERE id = 1".into(),
                "DELETE FROM lama WHERE id = 9".into(),
            ],
            true,
        )
        .await,
    );
    assert!(p.contains("1 perubahan sebelumnya sudah tersimpan"), "{p}");

    s.run("CREATE TABLE induk (kode varchar(9), tahun int, foto longblob, b binary(3), bit1 bit(9), teks text, js json, luas double, PRIMARY KEY (kode, tahun));
           CREATE TABLE anak (id int auto_increment primary key, kode varchar(9), tahun int, n int, dua int GENERATED ALWAYS AS (n * 2) VIRTUAL,
             FOREIGN KEY (kode, tahun) REFERENCES induk (kode, tahun));
           CREATE VIEW v AS SELECT kode FROM induk".into()).await.unwrap();
    s.run("INSERT INTO induk VALUES ('it''s', 1, 0x00FF5C27, 0x410042, b'100000001', 'a\\\\b\\nc\\0d é', '{\"a\": \"b\\\\\\\\c\"}', 1.5), ('', 2, '', NULL, NULL, NULL, NULL, NULL)".into()).await.unwrap();
    s.run("INSERT INTO anak (kode, tahun, n) VALUES ('it''s', 1, 21)".into())
        .await
        .unwrap();
    assert_eq!(
        kolom(
            &s.columns("goshell uji".into(), "anak".into())
                .await
                .unwrap(),
            "Ekstra"
        ),
        ["auto_increment", "", "", "", "VIRTUAL GENERATED"]
    );

    // DDL MySQL memuat nama database asal hanya di VIEW; tabelnya bisa dipulihkan ke database lain
    let port = std::env::var(var).unwrap().parse().unwrap();
    let tujuan = DbSession::connect(conn(engine, port, "root", "pulih"), None)
        .await
        .unwrap();
    let mut sql = String::from("SET FOREIGN_KEY_CHECKS = 0;\n");
    for t in ["anak", "induk"] {
        sql += &format!(
            "{}\n",
            s.dump_ddl("goshell uji".into(), t.into())
                .await
                .unwrap()
                .create
        );
        let isi = s.run_literals(format!("SELECT * FROM {t}")).await.unwrap();
        let n = if t == "anak" { 4 } else { isi.columns.len() };
        for b in &isi.rows {
            sql += &format!(
                "INSERT INTO {t} ({}) VALUES ({});\n",
                isi.columns[..n].join(", "),
                b[..n]
                    .iter()
                    .map(|v| v.clone().unwrap())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
    if let Err(e) = tujuan
        .run(format!("{sql}SET FOREIGN_KEY_CHECKS = 1;"))
        .await
    {
        panic!("{e}\n{sql}");
    }
    for q in [
        "SELECT kode, tahun, hex(foto), hex(b), hex(bit1), hex(teks), js, luas FROM induk ORDER BY tahun",
        "SELECT * FROM anak",
    ] {
        assert_eq!(satu(&tujuan, q).await, satu(&s, q).await, "{q}\n{sql}");
    }
    let v = s.dump_ddl("goshell uji".into(), "v".into()).await.unwrap();
    assert!(!v.data && v.create.contains("VIEW"), "{v:?}");
    s.run("DROP DATABASE `goshell uji`; DROP DATABASE pulih".into())
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mysql_dan_mariadb() {
    tokio::join!(
        mysql("GOSHELL_TEST_MYSQL", DbEngine::Mysql),
        mysql("GOSHELL_TEST_MARIADB", DbEngine::Mariadb)
    );
}

/// Redis kecil untuk tes tanpa server sungguhan: protokol RESP2, hanya perintah yang dipakai di bawah.
/// Tiap jawaban ditunda 0,7 detik di awal, meniru server jauh (pustakanya menyerah setelah 0,5 detik bila tidak diatur).
async fn redis_mini() -> u16 {
    use std::collections::BTreeMap;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut r, mut w) = l
            .accept()
            .await
            .map(|(s, _)| s.into_split())
            .map(|(r, w)| (BufReader::new(r), w))
            .unwrap();
        let mut isi: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
        let mut lambat = true;
        loop {
            let mut baris = String::new();
            if r.read_line(&mut baris).await.unwrap_or(0) == 0 {
                return;
            }
            let mut a: Vec<Vec<u8>> = vec![];
            for _ in 0..baris.trim()[1..].parse::<usize>().unwrap() {
                let mut n = String::new();
                r.read_line(&mut n).await.unwrap();
                let mut b = vec![0; n.trim()[1..].parse::<usize>().unwrap() + 2];
                r.read_exact(&mut b).await.unwrap();
                b.truncate(b.len() - 2);
                a.push(b);
            }
            let teks = |b: Option<&Vec<u8>>| {
                b.map_or(b"$-1\r\n".to_vec(), |b| {
                    [format!("${}\r\n", b.len()).as_bytes(), b, b"\r\n"].concat()
                })
            };
            let larik =
                |v: Vec<Vec<u8>>| [format!("*{}\r\n", v.len()).into_bytes(), v.concat()].concat();
            let jawab = match String::from_utf8_lossy(&a[0]).to_uppercase().as_str() {
                "FLUSHDB" => {
                    isi.clear();
                    if std::mem::take(&mut lambat) {
                        tokio::time::sleep(std::time::Duration::from_millis(700)).await;
                    }
                    b"+OK\r\n".to_vec()
                }
                "SET" | "MSET" => {
                    isi.extend(a[1..].chunks(2).map(|p| (p[0].clone(), p[1].clone())));
                    b"+OK\r\n".to_vec()
                }
                "GET" => teks(isi.get(&a[1])),
                "MGET" => larik(a[1..].iter().map(|k| teks(isi.get(k))).collect()),
                "EXISTS" => format!(":{}\r\n", isi.contains_key(&a[1]) as u8).into_bytes(),
                "SCAN" => {
                    // SCAN cursor MATCH pola COUNT n: seperti Redis, satu putaran boleh kosong walau belum habis
                    let (dari, n) = (
                        String::from_utf8_lossy(&a[1]).parse::<usize>().unwrap(),
                        1000,
                    );
                    let pola = String::from_utf8_lossy(&a[3])
                        .trim_end_matches('*')
                        .as_bytes()
                        .to_vec();
                    let kena = isi
                        .keys()
                        .skip(dari)
                        .take(n)
                        .filter(|k| k.starts_with(&pola))
                        .map(|k| teks(Some(k)))
                        .collect();
                    let lanjut = if dari + n < isi.len() { dari + n } else { 0 };
                    larik(vec![
                        teks(Some(&lanjut.to_string().into_bytes())),
                        larik(kena),
                    ])
                }
                _ => b"+OK\r\n".to_vec(), // AUTH, SELECT, CLIENT SETINFO
            };
            if w.write_all(&jawab).await.is_err() {
                return;
            }
        }
    });
    port
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn redis() {
    let s = match server("GOSHELL_TEST_REDIS", DbEngine::Redis, "", "3").await {
        Some(s) => s,
        None => DbSession::connect(conn(DbEngine::Redis, redis_mini().await, "", "3"), None)
            .await
            .unwrap(),
    };
    let ke = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    s.run("FLUSHDB".into()).await.unwrap();
    // Nilai apa pun kembali persis, termasuk baris baru, kutip, dan garis miring terbalik
    for v in [
        "",
        "a b",
        "it's",
        "{\n  \"a\": \"b\\\\c\"\n}",
        "\\",
        "# bukan komentar",
        "é\t",
    ] {
        s.redis_command(ke(&["SET", "kunci' \"aneh\"\n", v]))
            .await
            .unwrap();
        let r = s
            .redis_command(ke(&["GET", "kunci' \"aneh\"\n"]))
            .await
            .unwrap();
        assert_eq!(r.rows[0][1].as_deref(), Some(v));
    }
    // Perintah yang diketik: kutipan boleh melintasi baris, komentar dilewati, kutip yang tidak ditutup ditolak
    s.run("# contoh\nSET a \"satu\ndua\"\nSET b 'it\\'s'\n\nSET c \"x\\ty\"".into())
        .await
        .unwrap();
    assert_eq!(satu(&s, "MGET a b c").await, "0|satu\ndua\n1|it's\n2|x\ty");
    assert!(pesan(s.run("SET a it's\nDEL b".into()).await).contains("tidak ditutup"));
    assert_eq!(satu(&s, "EXISTS b").await, "0|1");
    // SCAN menelusuri sampai habis walau yang cocok jarang
    s.run(
        (0..20_000)
            .map(|i| format!("MSET lain:{i} x"))
            .collect::<Vec<_>>()
            .join("\n")
            .replace("\nMSET", ""),
    )
    .await
    .unwrap();
    s.run("SET cari:1 a\nSET cari:2 b".into()).await.unwrap();
    assert_eq!(
        s.redis_scan("cari:*".into(), 500).await.unwrap(),
        ["cari:1", "cari:2"]
    );
    assert_eq!(s.redis_scan("*".into(), 500).await.unwrap().len(), 500);
    s.run("FLUSHDB".into()).await.unwrap();
}
