//! Uji kompatibilitas format vault — sisi core Linux (salinan `core/tests/compat_vault.rs` repo Windows; isinya harus tetap sama, hanya format rustfmt yang berbeda).
//!
//! Fixture: `tests/fixtures/vault_kompat/` (`*.goshell` terenkripsi dengan password uji `raw::PASSWORD`, isi
//! plaintext-nya di `sumber/*.json`). Uji lintas core (Android/Linux) dijalankan `scripts/uji-kompat-vault.ps1`
//! dengan probe `tests/compat/probe.rs`; hasilnya dicatat di `docs/UJI-KOMPAT-VAULT.md`.
//!
//!     cargo test --test compat_vault

#[path = "compat/raw.rs"]
mod raw;

use std::fs;
use std::path::PathBuf;

use goshell_core::{CoreError, Vault};
use serde_json::{Value, json};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vault_kompat")
}

fn sumber(name: &str) -> Value {
    serde_json::from_slice(
        &fs::read(fixtures().join("sumber").join(format!("{name}.json"))).unwrap(),
    )
    .unwrap()
}

fn blob(name: &str) -> Vec<u8> {
    fs::read(fixtures().join(format!("{name}.goshell"))).unwrap()
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("goshell-kompat-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&d).unwrap();
    d.join(format!("{name}.goshell"))
}

/// Salin fixture ke folder sementara (vault lokal yang boleh diubah).
fn local_copy(name: &str) -> String {
    let p = tmp(name);
    fs::write(&p, blob(name)).unwrap();
    p.to_string_lossy().into_owned()
}

fn read_raw(path: &str) -> Value {
    raw::open_json(&fs::read(path).unwrap()).unwrap()
}

fn find<'a>(v: &'a Value, list: &str, id: &str) -> &'a Value {
    v[list]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == id)
        .unwrap_or_else(|| panic!("{list}/{id} tidak ada"))
}

#[test]
fn fixture_terenkripsi_sesuai_sumber() {
    for name in [
        "a",
        "b",
        "kosong",
        "masa-depan",
        "schema-4",
        "a-tanpa-audit",
    ] {
        let isi = raw::open_json(&blob(name)).unwrap();
        assert_eq!(
            isi,
            sumber(name),
            "{name}.goshell tidak sama dengan sumber/{name}.json — jalankan uji-kompat-vault.ps1 -BuatFixture"
        );
    }
}

/// Setiap field yang ditulis core ini untuk vault & record-nya harus ada di fixture `a`. Gagal di sini berarti ada
/// field baru di `VaultData`/record: tambahkan ke `sumber/a.json` (dan pertimbangkan menaikkan `VAULT_SCHEMA`).
/// Struct Team tidak bisa dibuat lewat API luring; cakupannya dijaga manual di `a.json`.
#[test]
fn fixture_mencakup_semua_field_vault() {
    let path = tmp("cakupan").to_string_lossy().into_owned();
    let v = Vault::create(path.clone(), raw::PASSWORD.into()).unwrap();
    let a = sumber("a");
    let tanpa_id = |x: &Value| {
        let mut x = x.clone();
        x["id"] = json!("");
        x
    };
    v.upsert_host(serde_json::from_value(tanpa_id(find(&a, "hosts", "h-1"))).unwrap())
        .unwrap();
    v.upsert_snippet(serde_json::from_value(tanpa_id(&a["snippets"][0])).unwrap())
        .unwrap();
    v.upsert_forward(serde_json::from_value(tanpa_id(&a["forwards"][0])).unwrap())
        .unwrap();
    v.upsert_database(serde_json::from_value(tanpa_id(&a["databases"][0])).unwrap())
        .unwrap();
    let key = v.generate_key("cakupan".into()).unwrap();
    v.start_log("h".into(), "h".into(), "u@h:22".into())
        .unwrap();
    v.set_api_store(a["api_store_json"].as_str().unwrap().into())
        .unwrap();
    v.set_db_meta(a["db_meta_json"].as_str().unwrap().into())
        .unwrap();
    let kh = tmp("known_hosts");
    fs::write(&kh, format!("cakupan.example.test {}\n", key.public_key)).unwrap();
    assert_eq!(
        v.import_known_hosts_file(kh.to_string_lossy().into_owned())
            .unwrap(),
        1
    );
    v.set_account_email(Some("x@example.test".into())).unwrap();
    let mut n = a["host_notes"][0].clone();
    (n["id"], n["host_id"]) = (json!(""), json!(v.hosts()[0].id));
    v.save_host_note(serde_json::from_value(n).unwrap())
        .unwrap();

    let dibuat = raw::key_shape(&read_raw(&path));
    let fixture = raw::key_shape(&a);
    let kurang: Vec<_> = dibuat.difference(&fixture).collect();
    assert!(
        kurang.is_empty(),
        "field belum ada di fixture a.json: {kurang:?}"
    );
}

#[test]
fn buka_simpan_tanpa_kehilangan() {
    let p = local_copy("a");
    let v = Vault::unlock(p.clone(), raw::PASSWORD.into()).unwrap();
    assert_eq!(v.hosts().len(), 3, "host aktif (tombstone tidak dihitung)");
    assert_eq!(v.db_meta().as_deref(), sumber("a")["db_meta_json"].as_str());
    v.set_account_email(v.account_email()).unwrap();
    let d = raw::diff(&sumber("a"), &read_raw(&p));
    assert!(d.is_empty(), "buka-simpan mengubah isi vault: {d:#?}");
}

#[test]
fn gabung_ke_vault_kosong_membawa_semua_data() {
    let p = local_copy("kosong");
    let v = Vault::unlock(p.clone(), raw::PASSWORD.into()).unwrap();
    let o = v.merge_remote(blob("a")).unwrap();
    assert!(o.local_changed && !o.remote_outdated);
    let d = raw::diff(&sumber("a"), &read_raw(&p));
    // account_email tidak ikut merge (milik perangkat); selain itu semua data a terbawa
    assert!(d.hilang.is_empty() && d.tambah.is_empty(), "{d:#?}");
    assert_eq!(
        d.beda,
        vec![r#"account_email: "pemilik-a@example.test" → null"#.to_string()]
    );
}

/// Aturan merge referensi (core Windows) yang diharapkan sama di semua platform.
#[test]
fn aturan_merge_referensi() {
    let p = local_copy("a");
    let v = Vault::unlock(p.clone(), raw::PASSWORD.into()).unwrap();
    let o = v.merge_remote(blob("b")).unwrap();
    assert!(o.local_changed && o.remote_outdated, "{o:?}");
    let r = read_raw(&p);
    let (a, b) = (sumber("a"), sumber("b"));
    // Record: updated_at terbaru menang; seri → lokal bertahan; tombstone lebih baru menang & rahasianya dibersihkan
    assert_eq!(
        find(&r, "hosts", "h-1")["label"],
        find(&b, "hosts", "h-1")["label"]
    );
    assert_eq!(
        find(&r, "hosts", "h-2")["label"],
        find(&a, "hosts", "h-2")["label"]
    );
    let h4 = find(&r, "hosts", "h-4");
    assert_eq!(
        (
            h4["deleted"].clone(),
            h4["password"].clone(),
            h4["env"].clone()
        ),
        (json!(true), Value::Null, json!([]))
    );
    assert_eq!(find(&r, "hosts", "h-del")["deleted"], true);
    assert_eq!(find(&r, "hosts", "h-3")["label"], "baru-di-B");
    assert_eq!(
        find(&r, "keys", "k-1")["label"],
        find(&a, "keys", "k-1")["label"]
    );
    assert_eq!(find(&r, "forwards", "f-1")["deleted"], true);
    find(&r, "snippets", "s-2");
    find(&r, "logs", "l-2");
    assert_eq!(find(&r, "databases", "d-1")["tls_verify"], false);
    find(&r, "known_hosts", "kh-2");
    assert_eq!(find(&r, "host_notes", "n-1"), find(&b, "host_notes", "n-1"));
    assert_eq!(find(&r, "host_notes", "n-2"), find(&a, "host_notes", "n-2"));
    find(&r, "host_notes", "n-3");
    // Data per perangkat: lokal bertahan
    assert_eq!(r["account_email"], a["account_email"]);
    assert_eq!(r["audit_key"], a["audit_key"]);
    // Identitas Team: yang dibuat lebih dulu menang; keanggotaan team: record biasa (updated_at)
    assert_eq!(r["team_identity"], b["team_identity"]);
    assert_eq!(find(&r, "teams", "t-1"), find(&b, "teams", "t-1"));
    // API Client & metadata DB: last-writer-wins utuh per blok
    assert_eq!(r["api_store_json"], b["api_store_json"]);
    assert_eq!(r["db_meta_json"], a["db_meta_json"]);
    assert_eq!(r["schema"], 3);
}

/// Karakterisasi perilaku saat ini: field yang tidak dikenal core (vault dari versi lebih baru yang tidak menaikkan
/// `schema`) DIBUANG saat vault disimpan ulang. Inilah mekanisme kehilangan data lintas versi; lihat
/// docs/UJI-KOMPAT-VAULT.md. Bila suatu saat field tak dikenal dipertahankan, ubah uji ini.
#[test]
fn karakterisasi_field_tak_dikenal_dibuang() {
    let p = local_copy("masa-depan");
    let v = Vault::unlock(p.clone(), raw::PASSWORD.into()).unwrap();
    v.set_account_email(v.account_email()).unwrap();
    let mut hilang = raw::diff(&sumber("masa-depan"), &read_raw(&p)).hilang;
    hilang.sort();
    assert_eq!(
        hilang,
        vec![
            "fitur_masa_depan_json",
            "fitur_masa_depan_updated_at",
            "hosts[id=h-1].fitur_host_baru",
            "teams[id=t-1].fitur_team_baru",
        ]
    );
}

/// Schema 4 fase A (doc `VAULT_SCHEMA`): vault `schema` 4 dibuka & digabung tanpa kehilangan data, dan nilai 4
/// dipertahankan (merge = maksimum). Sebelum fase A fixture ini ditolak `VaultTooNew {4, 3}`.
#[test]
fn schema_4_diterima() {
    let p = local_copy("schema-4");
    let v = Vault::unlock(p.clone(), raw::PASSWORD.into()).unwrap();
    assert_eq!(v.hosts().len(), 3, "host aktif (tombstone tidak dihitung)");
    assert_eq!(
        v.db_meta().as_deref(),
        sumber("schema-4")["db_meta_json"].as_str()
    );
    v.set_account_email(v.account_email()).unwrap();
    let d = raw::diff(&sumber("schema-4"), &read_raw(&p));
    assert!(
        d.is_empty(),
        "buka-simpan vault schema 4 mengubah isi: {d:#?}"
    );

    let p = local_copy("a");
    let v = Vault::unlock(p.clone(), raw::PASSWORD.into()).unwrap();
    let o = v.merge_remote(blob("schema-4")).unwrap();
    assert!(o.local_changed && !o.remote_outdated, "{o:?}");
    let d = raw::diff(&sumber("schema-4"), &read_raw(&p));
    assert!(
        d.is_empty(),
        "gabung a + schema-4 harus = schema-4 (data a utuh, schema 4): {d:#?}"
    );
    // tulis berikutnya tidak menurunkan schema
    v.set_db_meta("{}".into()).unwrap();
    assert_eq!(read_raw(&p)["schema"], 4);
    // arah sebaliknya: lokal schema 4, remote schema 3 → lokal tetap 4, remote dianggap usang
    let p = local_copy("schema-4");
    let v = Vault::unlock(p.clone(), raw::PASSWORD.into()).unwrap();
    let o = v.merge_remote(blob("a")).unwrap();
    assert!(!o.local_changed && o.remote_outdated, "{o:?}");
    assert!(raw::diff(&sumber("schema-4"), &read_raw(&p)).is_empty());
}

/// Schema 5 fase A (`host_notes`): vault `schema` 5 dibuka, disimpan ulang & digabung tanpa kehilangan catatan, dan
/// nilai 5 dipertahankan. Blob dibuat saat uji dari `sumber/a.json`.
#[test]
fn schema_5_diterima_dan_catatan_host_utuh() {
    let mut s5 = sumber("a");
    s5["schema"] = json!(5);
    let blob5 = raw::seal(serde_json::to_string(&s5).unwrap().as_bytes());
    let p = tmp("schema-5");
    fs::write(&p, &blob5).unwrap();
    let p = p.to_string_lossy().into_owned();
    let v = Vault::unlock(p.clone(), raw::PASSWORD.into()).unwrap();
    assert_eq!(v.host_notes("h-1".into())[0].text, "restart lewat pm2");
    v.set_account_email(v.account_email()).unwrap();
    let d = raw::diff(&s5, &read_raw(&p));
    assert!(
        d.is_empty(),
        "buka-simpan vault schema 5 mengubah isi: {d:#?}"
    );

    let p = local_copy("kosong");
    let v = Vault::unlock(p.clone(), raw::PASSWORD.into()).unwrap();
    v.merge_remote(blob5).unwrap();
    let r = read_raw(&p);
    assert_eq!(
        (&r["host_notes"], &r["schema"]),
        (&s5["host_notes"], &json!(5))
    );
}

/// Vault `schema` = `VAULT_SCHEMA + 1` (6) tetap ditolak `VaultTooNew` tanpa mengubah berkas lokal. Blob dibuat saat
/// uji dari `sumber/a.json` (header fixture yang sama), jadi tidak perlu fixture `.goshell` baru.
#[test]
fn schema_lebih_baru_ditolak() {
    let mut s6 = sumber("a");
    s6["schema"] = json!(6);
    let blob6 = raw::seal(serde_json::to_string(&s6).unwrap().as_bytes());
    let p = tmp("schema-6");
    fs::write(&p, &blob6).unwrap();
    let p = p.to_string_lossy().into_owned();
    assert!(matches!(
        Vault::unlock(p.clone(), raw::PASSWORD.into()),
        Err(CoreError::VaultTooNew {
            found: 6,
            supported: 5
        })
    ));
    assert_eq!(
        fs::read(&p).unwrap(),
        blob6,
        "unlock yang ditolak tidak boleh menulis berkas"
    );
    for lokal in ["a", "kosong", "schema-4"] {
        let p = local_copy(lokal);
        let v = Vault::unlock(p.clone(), raw::PASSWORD.into()).unwrap();
        assert!(matches!(
            v.merge_remote(blob6.clone()),
            Err(CoreError::VaultTooNew {
                found: 6,
                supported: 5
            })
        ));
        assert_eq!(
            fs::read(&p).unwrap(),
            blob(lokal),
            "vault lokal {lokal} berubah setelah merge ditolak"
        );
    }
}

/// Fase B lewat API publik, dibaca MENTAH dari berkas: fixture schema 0 (`kosong` = vault baru) / 3 (`a`, `b`,
/// `a-tanpa-audit`) setelah operasi tulis umum tetap bertuliskan `schema` ≤ 3, lalu `set_db_meta` (titik tulis fase B)
/// menaikkannya ke 4. (Tingkat tiap titik tulis & operasi Team diuji di tes unit `fase_b_*` vault.rs/team.rs.)
#[test]
fn fase_b_hanya_set_db_meta_menulis_schema_4() {
    let a = sumber("a");
    let tanpa_id = |x: &Value| {
        let mut x = x.clone();
        x["id"] = json!("");
        x
    };
    // `kosong` = vault baru (semua default, schema 0) dengan header fixture, sehingga bisa di-merge dengan fixture
    // lain; vault dari `Vault::create` (header acak) diuji di tes unit vault.rs.
    for nama in ["kosong", "a", "b", "a-tanpa-audit"] {
        let p = local_copy(nama);
        let awal = read_raw(&p)["schema"].as_u64().unwrap_or(0);
        let v = Vault::unlock(p.clone(), raw::PASSWORD.into()).unwrap();
        let mut sebelum = awal;
        let mut cek = |op: &str| {
            let s = read_raw(&p)["schema"].as_u64().unwrap_or(0);
            assert!(
                s <= 3,
                "{nama} / {op}: schema berkas {s} > 3 (operasi ini tidak menyentuh field schema 4)"
            );
            assert!(s >= sebelum, "{nama} / {op}: schema turun {sebelum} → {s}");
            sebelum = s;
        };
        v.upsert_host(serde_json::from_value(tanpa_id(find(&a, "hosts", "h-1"))).unwrap())
            .unwrap();
        cek("upsert_host");
        v.upsert_snippet(serde_json::from_value(tanpa_id(&a["snippets"][0])).unwrap())
            .unwrap();
        cek("upsert_snippet");
        v.upsert_database(serde_json::from_value(tanpa_id(&a["databases"][0])).unwrap())
            .unwrap();
        cek("upsert_database");
        v.set_api_store(a["api_store_json"].as_str().unwrap().into())
            .unwrap();
        cek("set_api_store");
        let key = v.generate_key("fase-a".into()).unwrap();
        let kh = tmp("known_hosts");
        fs::write(&kh, format!("fase-a.example.test {}\n", key.public_key)).unwrap();
        assert_eq!(
            v.import_known_hosts_file(kh.to_string_lossy().into_owned())
                .unwrap(),
            1
        );
        cek("import_known_hosts_file");
        v.merge_remote(blob("b")).unwrap();
        cek("merge_remote b");
        v.merge_remote(blob("a")).unwrap();
        cek("merge_remote a");
        v.set_account_email(Some("fase-a@example.test".into()))
            .unwrap();
        cek("set_account_email");
        assert_eq!(
            sebelum, 3,
            "{nama}: known host & merge dengan a/b (schema 3) → 3"
        );
        v.set_db_meta(a["db_meta_json"].as_str().unwrap().into())
            .unwrap();
        assert_eq!(
            read_raw(&p)["schema"].as_u64(),
            Some(4),
            "{nama}: set_db_meta (fase B) → 4"
        );
    }
}

/// `audit_key` dari remote menandai `local_changed` dan langsung ditulis ke berkas, walau itu satu-satunya perubahan
/// (aturan core Linux, dijadikan standar 2026-12-10; sebelumnya Windows/Android hanya menyalin ke memori sehingga
/// kunci audit/rekaman antarperangkat bisa berbeda). Lihat docs/UJI-KOMPAT-VAULT.md T3.
#[test]
fn audit_key_dari_remote_langsung_disimpan() {
    let p = local_copy("a-tanpa-audit");
    let v = Vault::unlock(p.clone(), raw::PASSWORD.into()).unwrap();
    let o = v.merge_remote(blob("a")).unwrap();
    assert!(o.local_changed && !o.remote_outdated, "{o:?}");
    assert_eq!(read_raw(&p)["audit_key"], sumber("a")["audit_key"]);
}

/// `audit_key` lokal tidak pernah diganti oleh remote, dan remote tanpa `audit_key` tidak mengubah apa pun.
#[test]
fn audit_key_lokal_bertahan() {
    let p = local_copy("a");
    let v = Vault::unlock(p.clone(), raw::PASSWORD.into()).unwrap();
    let o = v.merge_remote(blob("a-tanpa-audit")).unwrap();
    assert!(!o.local_changed, "{o:?}");
    let o = v.merge_remote(blob("b")).unwrap();
    assert!(o.local_changed, "{o:?}");
    assert_eq!(read_raw(&p)["audit_key"], sumber("a")["audit_key"]);
}
