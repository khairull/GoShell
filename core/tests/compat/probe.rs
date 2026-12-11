//! Probe kompatibilitas format vault untuk SATU salinan core GoShell (Windows/Android/Linux).
//!
//! Berkas ini tidak dikompilasi oleh `cargo test` repo Windows. `scripts/uji-kompat-vault.ps1` membuat crate
//! sementara per core (dependensi `goshell-core` = path core itu, `Cargo.lock` disalin dari core itu) yang memakai
//! berkas ini sebagai `main`. Hanya API publik yang sama di semua core yang dipakai: `Vault::unlock`,
//! `merge_remote`, `encrypted_blob`, `set_account_email`, getter daftar; `db_meta()` hanya bila fitur `db_meta`.
//!
//! Subperintah:
//!   probe buat-fixture <dir-fixture>                     — enkripsi ulang `sumber/*.json` → `<nama>.goshell`
//!   probe jalankan <dir-fixture> <dir-hasil> <label> [keterangan]
//!   probe banding  <dir-fixture> <dir-hasil> <label-referensi>
//!
//! Isi vault hasil setiap skenario dibaca MENTAH (lihat `raw.rs`), bukan lewat struct core, sehingga field yang
//! dibuang core saat menyimpan ulang terlihat sebagai "hilang".

mod raw;

use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let arg = |i: usize, what: &str| a.get(i).cloned().unwrap_or_else(|| panic!("argumen kurang: {what}"));
    let code = match a.get(1).map(String::as_str) {
        Some("buat-fixture") => buat_fixture(Path::new(&arg(2, "dir-fixture"))),
        Some("jalankan") => jalankan(
            Path::new(&arg(2, "dir-fixture")),
            Path::new(&arg(3, "dir-hasil")),
            &arg(4, "label"),
            a.get(5).map(String::as_str).unwrap_or(""),
        ),
        Some("banding") => banding(Path::new(&arg(2, "dir-fixture")), Path::new(&arg(3, "dir-hasil")), &arg(4, "label-referensi")),
        _ => {
            eprintln!("pakai: probe buat-fixture|jalankan|banding …");
            2
        }
    };
    std::process::exit(code);
}

fn read_json(p: &Path) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap_or_else(|e| panic!("baca {}: {e}", p.display())))
        .unwrap_or_else(|e| panic!("JSON {}: {e}", p.display()))
}

fn write_json(p: &Path, v: &Value) {
    let mut s = serde_json::to_string_pretty(v).unwrap();
    s.push('\n');
    fs::write(p, s).unwrap_or_else(|e| panic!("tulis {}: {e}", p.display()));
}

// ---------------------------------------------------------------- buat-fixture

/// `masa-depan` = `a` + field yang belum dikenal core mana pun (meniru vault dari versi lebih baru yang lupa menaikkan
/// `schema`). `schema-4` = `a` dengan `schema` 4 (fase A: core yang sudah `VAULT_SCHEMA = 4` harus membukanya tanpa
/// kehilangan data; core lama menolak `VaultTooNew`). `a-tanpa-audit` = `a` tanpa `audit_key` (perangkat yang belum
/// pernah mengaktifkan audit). `schema-5` (harus ditolak semua core) tidak disimpan sebagai fixture: dibuat saat
/// `jalankan` dari `sumber/a.json`, lihat [`buat_turunan_saat_jalan`].
fn turunan(a: &Value) -> (Value, Value, Value) {
    let mut md = a.clone();
    md["fitur_masa_depan_json"] = json!("{\"contoh\":true}");
    md["fitur_masa_depan_updated_at"] = json!(1765000099000i64);
    md["hosts"][0]["fitur_host_baru"] = json!("nilai-baru");
    md["teams"][0]["fitur_team_baru"] = json!(["x"]);
    let mut s4 = a.clone();
    s4["schema"] = json!(4);
    let mut ta = a.clone();
    ta["audit_key"] = Value::Null;
    (md, s4, ta)
}

fn buat_fixture(dir: &Path) -> i32 {
    let src = dir.join("sumber");
    let a = read_json(&src.join("a.json"));
    let (md, s4, ta) = turunan(&a);
    write_json(&src.join("masa-depan.json"), &md);
    write_json(&src.join("schema-4.json"), &s4);
    write_json(&src.join("a-tanpa-audit.json"), &ta);
    for name in ["a", "b", "kosong", "masa-depan", "schema-4", "a-tanpa-audit"] {
        let v = read_json(&src.join(format!("{name}.json")));
        let blob = raw::seal(serde_json::to_string(&v).unwrap().as_bytes());
        fs::write(dir.join(format!("{name}.goshell")), blob).unwrap();
        println!("fixture {name}.goshell");
    }
    0
}

// ---------------------------------------------------------------- jalankan

use goshell_core::Vault;

struct Ctx {
    fixtures: PathBuf,
    work: PathBuf,
    out: PathBuf,
}

impl Ctx {
    fn fixture(&self, name: &str) -> PathBuf {
        let turunan = self.work.join("turunan").join(format!("{name}.goshell"));
        if turunan.exists() { turunan } else { self.fixtures.join(format!("{name}.goshell")) }
    }
    /// Salin fixture ke folder kerja (vault lokal yang akan diubah core).
    fn local(&self, scenario: &str, from: &str) -> String {
        let p = self.work.join(format!("{scenario}.goshell"));
        fs::copy(self.fixture(from), &p).expect("salin fixture");
        p.to_string_lossy().into_owned()
    }
}

/// Fixture turunan yang dibuat saat uji (tidak di-commit): `schema-5` = `a` dengan `schema` 5, lebih tinggi dari
/// `VAULT_SCHEMA` semua core (fase A = 4) sehingga harus ditolak di mana pun tanpa mengubah vault lokal.
fn buat_turunan_saat_jalan(ctx: &Ctx) {
    let dir = ctx.work.join("turunan");
    fs::create_dir_all(&dir).unwrap();
    let mut s5 = read_json(&ctx.fixtures.join("sumber").join("a.json"));
    s5["schema"] = json!(5);
    fs::write(dir.join("schema-5.goshell"), raw::seal(serde_json::to_string(&s5).unwrap().as_bytes())).unwrap();
}

fn galat(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}

/// Hasil satu skenario: isi mentah vault lokal sesudahnya (bila ada) + hasil merge.
fn record(ctx: &Ctx, name: &str, local_path: Option<&str>, outcome: Option<Value>, err: Option<String>) -> Value {
    let hasil = local_path.and_then(|p| fs::read(p).ok()).map(|b| raw::open_json(&b).expect("baca vault hasil"));
    if let Some(h) = &hasil {
        write_json(&ctx.out.join(format!("{name}.json")), h);
    }
    let r = json!({ "skenario": name, "galat": err, "outcome": outcome });
    println!("  {name}: {}", if let Some(e) = r["galat"].as_str() { format!("galat {e}") } else { format!("ok {}", r["outcome"]) });
    r
}

fn outcome_json(o: &goshell_core::SyncOutcome) -> Value {
    json!({ "local_changed": o.local_changed, "remote_outdated": o.remote_outdated })
}

/// Buka vault lalu paksa simpan ulang tanpa mengubah data (`set_account_email` dengan nilai yang sama).
fn buka_simpan(ctx: &Ctx, name: &str, from: &str) -> Value {
    let p = ctx.local(name, from);
    match Vault::unlock(p.clone(), raw::PASSWORD.into()) {
        Ok(v) => {
            let e = v.account_email();
            let err = v.set_account_email(e).err().map(galat);
            record(ctx, name, Some(&p), None, err)
        }
        Err(e) => record(ctx, name, None, None, Some(galat(e))),
    }
}

/// Buka `local` lalu gabungkan blob `remote` dengan `merge_remote`.
fn gabung(ctx: &Ctx, name: &str, local: &str, remote: &str) -> Value {
    let p = ctx.local(name, local);
    let blob = fs::read(ctx.fixture(remote)).unwrap();
    match Vault::unlock(p.clone(), raw::PASSWORD.into()) {
        Ok(v) => match v.merge_remote(blob) {
            Ok(o) => record(ctx, name, Some(&p), Some(outcome_json(&o)), None),
            Err(e) => record(ctx, name, Some(&p), None, Some(galat(e))),
        },
        Err(e) => record(ctx, name, None, None, Some(galat(e))),
    }
}

/// Ringkasan field yang terbaca lewat API publik core setelah membuka fixture `a`.
fn api_summary(ctx: &Ctx) -> Value {
    let p = ctx.local("api", "a");
    let v = match Vault::unlock(p, raw::PASSWORD.into()) {
        Ok(v) => v,
        Err(e) => return json!({ "galat": galat(e) }),
    };
    #[cfg(feature = "db_meta")]
    let db_meta = json!(v.db_meta().map(|s| s.len()));
    #[cfg(not(feature = "db_meta"))]
    let db_meta = json!("API tidak ada");
    json!({
        "hosts_aktif": v.hosts().len(),
        "keys": v.keys().len(),
        "snippets": v.snippets().len(),
        "forwards": v.forwards().len(),
        "logs": v.logs().len(),
        "databases": v.databases().len(),
        "known_hosts": v.known_hosts().len(),
        "account_email": v.account_email(),
        "api_store_panjang": v.api_store().map(|s| s.len()),
        "db_meta_panjang": db_meta,
        "encrypted_blob_byte": v.encrypted_blob().map(|b| b.len()).ok(),
    })
}

fn jalankan(fixtures: &Path, out_root: &Path, label: &str, ket: &str) -> i32 {
    let out = out_root.join(label);
    let work = out.join("kerja");
    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(&work).unwrap();
    let ctx = Ctx { fixtures: fixtures.to_path_buf(), work, out: out.clone() };
    println!("[{label}] {ket}");
    buat_turunan_saat_jalan(&ctx);
    let skenario = vec![
        buka_simpan(&ctx, "buka-simpan-a", "a"),
        gabung(&ctx, "gabung-kosong-a", "kosong", "a"),
        gabung(&ctx, "gabung-a-b", "a", "b"),
        gabung(&ctx, "gabung-b-a", "b", "a"),
        buka_simpan(&ctx, "buka-simpan-masa-depan", "masa-depan"),
        gabung(&ctx, "gabung-a-masa-depan", "a", "masa-depan"),
        gabung(&ctx, "gabung-tanpa-audit-a", "a-tanpa-audit", "a"),
        buka_simpan(&ctx, "buka-schema-4", "schema-4"),
        gabung(&ctx, "gabung-a-schema-4", "a", "schema-4"),
        buka_simpan(&ctx, "buka-schema-5", "schema-5"),
        gabung(&ctx, "gabung-a-schema-5", "a", "schema-5"),
    ];
    let lap = json!({
        "label": label,
        "keterangan": ket,
        "fitur_db_meta": cfg!(feature = "db_meta"),
        "api": api_summary(&ctx),
        "skenario": skenario,
    });
    write_json(&out.join("laporan.json"), &lap);
    let _ = fs::remove_dir_all(&ctx.work);
    0
}

// ---------------------------------------------------------------- banding

/// Dengan apa hasil skenario dibandingkan: sumber fixture (buka-simpan) atau hasil core referensi (gabung).
fn pembanding(scenario: &str) -> Option<&'static str> {
    match scenario {
        "buka-simpan-a" => Some("a"),
        "buka-simpan-masa-depan" => Some("masa-depan"),
        // Fase A schema 4: core yang menerima schema 4 tidak boleh kehilangan apa pun (core lama: galat VaultTooNew)
        "buka-schema-4" => Some("schema-4"),
        // Selalu ditolak: vault lokal harus tetap sama dengan sumber `a`
        "gabung-a-schema-5" => Some("a"),
        _ => None,
    }
}

fn banding(fixtures: &Path, out_root: &Path, ref_label: &str) -> i32 {
    let src = |n: &str| read_json(&fixtures.join("sumber").join(format!("{n}.json")));
    let mut labels: Vec<String> = fs::read_dir(out_root)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().join("laporan.json").exists())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    labels.sort();
    labels.retain(|l| l != ref_label);
    labels.insert(0, ref_label.to_string());
    let laporan: Vec<Value> = labels.iter().map(|l| read_json(&out_root.join(l).join("laporan.json"))).collect();
    let hasil = |label: &str, sc: &str| -> Option<Value> {
        let p = out_root.join(label).join(format!("{sc}.json"));
        p.exists().then(|| read_json(&p))
    };
    let scenarios: Vec<String> =
        laporan[0]["skenario"].as_array().unwrap().iter().map(|s| s["skenario"].as_str().unwrap().to_string()).collect();

    let mut md = String::new();
    let mut detail = String::new();
    let mut masalah = 0usize;
    md.push_str("# Ringkasan uji kompatibilitas vault\n\n");
    md.push_str(&format!("Referensi: `{ref_label}`. Dibuat oleh `probe banding`.\n\n"));
    md.push_str("| Label | Keterangan | db_meta API | Ringkasan API (fixture a) |\n|---|---|---|---|\n");
    for l in &laporan {
        md.push_str(&format!(
            "| `{}` | {} | {} | `{}` |\n",
            l["label"].as_str().unwrap_or(""),
            l["keterangan"].as_str().unwrap_or(""),
            if l["fitur_db_meta"].as_bool() == Some(true) { "ada" } else { "tidak ada" },
            l["api"]
        ));
    }
    md.push_str("\nSel tabel: `outcome` merge (L = local_changed, R = remote_outdated) lalu selisih isi vault hasil. ");
    md.push_str("Skenario `buka-simpan-*` dibandingkan dengan sumber fixture; skenario lain dibandingkan dengan hasil referensi.\n\n");
    md.push_str(&format!("| Skenario | {} |\n|---|{}\n", labels.iter().map(|l| format!("`{l}`")).collect::<Vec<_>>().join(" | "), "---|".repeat(labels.len())));
    for sc in &scenarios {
        let mut row = format!("| `{sc}` |");
        for (i, l) in labels.iter().enumerate() {
            let rep = laporan[i]["skenario"].as_array().unwrap().iter().find(|s| s["skenario"] == sc.as_str()).cloned().unwrap_or(Value::Null);
            let mut cell = String::new();
            if let Some(e) = rep["galat"].as_str() {
                let short: String = e.chars().take(40).collect();
                cell.push_str(&format!("galat `{short}` "));
            }
            if let Some(o) = rep["outcome"].as_object() {
                cell.push_str(&format!(
                    "L={} R={} ",
                    if o["local_changed"] == true { 1 } else { 0 },
                    if o["remote_outdated"] == true { 1 } else { 0 }
                ));
            }
            let base = match pembanding(sc) {
                Some(n) => Some((format!("sumber/{n}.json"), src(n))),
                None if i > 0 => hasil(ref_label, sc).map(|v| (format!("hasil `{ref_label}`"), v)),
                None => None,
            };
            if let (Some((nama, b)), Some(h)) = (base, hasil(l, sc)) {
                let d = raw::diff(&b, &h);
                cell.push_str(&d.ringkas());
                // Kehilangan saat buka-simpan `a` (format saat ini) atau beda dengan referensi = masalah.
                let wajib_utuh = matches!(sc.as_str(), "buka-simpan-a" | "buka-schema-4" | "gabung-a-schema-5");
                let fatal = (wajib_utuh && !d.is_empty()) || (pembanding(sc).is_none() && !d.is_empty());
                if fatal {
                    masalah += 1;
                }
                if !d.is_empty() {
                    detail.push_str(&format!("\n### `{l}` — `{sc}` dibanding {nama}\n\n"));
                    for (judul, xs) in [("hilang", &d.hilang), ("tambah", &d.tambah), ("beda", &d.beda)] {
                        for x in xs.iter() {
                            detail.push_str(&format!("- {judul}: `{x}`\n"));
                        }
                    }
                }
            } else if rep["galat"].is_null() && i > 0 && hasil(l, sc).is_none() && hasil(ref_label, sc).is_some() {
                cell.push_str("tidak ada hasil");
                masalah += 1;
            }
            // schema-5 wajib ditolak semua core
            if sc.ends_with("schema-5") && rep["galat"].is_null() {
                cell.push_str(" DITERIMA (harus VaultTooNew)");
                masalah += 1;
            }
            row.push_str(&format!(" {} |", cell.trim()));
        }
        md.push_str(&row);
        md.push('\n');
    }
    // Perubahan yang dilakukan merge referensi terhadap vault lokalnya (dokumentasi aturan merge).
    detail.push_str("\n## Perubahan oleh merge pada core referensi (terhadap vault lokal sebelum merge)\n");
    for (sc, local) in [("gabung-kosong-a", "kosong"), ("gabung-a-b", "a"), ("gabung-b-a", "b"), ("gabung-a-masa-depan", "a"), ("gabung-tanpa-audit-a", "a-tanpa-audit")] {
        if let Some(h) = hasil(ref_label, sc) {
            let d = raw::diff(&src(local), &h);
            detail.push_str(&format!("\n### `{sc}` (lokal = sumber/{local}.json): {}\n\n", d.ringkas()));
            for (judul, xs) in [("hilang", &d.hilang), ("tambah", &d.tambah), ("beda", &d.beda)] {
                for x in xs.iter() {
                    detail.push_str(&format!("- {judul}: `{x}`\n"));
                }
            }
        }
    }
    md.push_str(&format!("\n**Masalah kompatibilitas: {masalah}**\n\n## Rincian selisih\n{detail}"));
    fs::write(out_root.join("ringkasan.md"), &md).unwrap();
    println!("{md}");
    if masalah > 0 { 1 } else { 0 }
}
