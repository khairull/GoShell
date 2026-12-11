# Uji kompatibilitas format vault lintas core (Windows · Android · Linux)

Tanggal uji: 2026-12-09. Status: uji dibuat; temuan & usulan di bawah **belum** diperbaiki (perilaku aplikasi tidak diubah).

GoShell punya tiga salinan core Rust yang membaca/menulis vault `GOSH` v2 yang sama dan saling `merge_remote` lewat
sync. Uji ini memastikan setiap salinan **tidak membuang field** saat membuka-menyimpan ulang dan **menggabungkan
dengan aturan yang sama**.

## 1. Cara menjalankan

```powershell
cd core; cargo test --test compat_vault        # sisi Windows (referensi), cepat, ikut cargo test biasa
scripts\uji-kompat-vault.ps1                   # lintas core: Windows + Android (HEAD & working tree) + Linux
scripts\uji-kompat-vault.ps1 -Hanya linux      # sebagian (Windows selalu ikut sebagai referensi)
scripts\uji-kompat-vault.ps1 -BuatFixture      # enkripsi ulang fixture setelah mengubah sumber/*.json
```

- Script membuat crate probe sementara per core di `%TEMP%\goshell-kompat-vault\probe-<label>` (dependensi
  `goshell-core` = path core itu, `Cargo.lock` disalin dari core itu) dengan `CARGO_TARGET_DIR` bersama di
  `%TEMP%\goshell-kompat-vault\target`. Repo Android & Linux **hanya dibaca**; versi Android ter-commit diambil dengan
  `git archive HEAD core`. Build pertama memakan puluhan menit (empat core penuh), berikutnya hanya probe (detik–menit).
- Hasil: `%TEMP%\goshell-kompat-vault\hasil\ringkasan.md` (+ isi vault hasil per skenario `hasil\<label>\*.json`).
  Kode keluar 1 bila ada field hilang atau hasil merge berbeda dari referensi Windows.
- **Ruang disk:** folder `target` bersama tumbuh ±3,5 GB. Pada 2026-12-10 folder ini memenuhi drive C: (0 MB tersisa).
  Bila C: sempit, arahkan ke drive lain: `scripts\uji-kompat-vault.ps1 -DirKerja D:\claude\shell\goshell-kompat-vault-kerja`
  (di luar repo). Folder kerja aman dihapus kapan saja; build berikutnya membuatnya lagi.

Berkas:

| Berkas | Isi |
|---|---|
| `core/tests/fixtures/vault_kompat/sumber/*.json` | Isi plaintext fixture (dapat dibaca/diubah) |
| `core/tests/fixtures/vault_kompat/*.goshell` | Fixture terenkripsi, password uji `uji-kompat-vault-2026`, salt tetap (semua fixture berheader sama agar bisa di-`merge_remote`), Argon2id 19 MiB/2 iterasi |
| `core/tests/compat/raw.rs` | Baca/tulis `GOSH` v2 mentah + pembanding JSON (tanpa struct `VaultData` core mana pun) |
| `core/tests/compat/probe.rs` | Program probe per core: `buat-fixture`, `jalankan`, `banding` |
| `core/tests/compat_vault.rs` | 11 tes core Windows: fixture = sumber, cakupan field, buka-simpan, aturan merge, schema 4 diterima (fase A) tetapi tidak pernah ditulis, schema 5 ditolak tanpa mengubah vault lokal, karakterisasi |
| `scripts/uji-kompat-vault.ps1` | Penggerak lintas core |

Semua rahasia di fixture (password, kunci, token) adalah **nilai palsu** untuk uji.

### Fixture

- `a` — semua jenis data `VaultData`: hosts (proxy SOCKS5/HTTP, env, jump host, ikon, OS, field Team, tombstone),
  keys, snippets, forwards, logs, databases (TLS + CA), `account_email`, `audit_key`, known_hosts, `team_identity`,
  teams (members, reviews, `member_snapshots` berisi `TeamBundle` lengkap, `prev_team_keys`, `pending_removals`,
  `missing_share_syncs`, `api_shared_at`), `api_store_json`, `db_meta_json`, schema 3.
- `b` — konflik terhadap `a`: record lebih baru/lebih lama/seri, tombstone baru yang masih membawa rahasia, record baru,
  identitas Team lebih tua, epoch team baru, `api_store` lebih baru, `db_meta` lebih lama, email & audit_key lain.
- `kosong` — vault baru (semua default, schema 0). `a-tanpa-audit` — `a` tanpa `audit_key`.
- `masa-depan` — `a` + field yang tidak dikenal core mana pun, schema tetap 3 (meniru versi baru yang lupa menaikkan schema).
- `schema-4` — `a` dengan schema 4.

Tes `fixture_mencakup_semua_field_vault` membuat vault lewat API core Windows (host, key, snippet, forward, DB, log,
known host, API store, db_meta) dan gagal bila ada field yang ditulis core tetapi belum ada di `a.json` — jadi field
baru di `VaultData`/record wajib ditambahkan ke fixture. Struct Team tidak bisa dibuat luring; cakupannya dijaga manual.

## 2. Hasil 2026-12-09

| Label | Core yang diuji |
|---|---|
| `windows` (referensi) | `goshell/core` 0.8.6, branch `windows` @ `13f0a4c`, working tree bersih |
| `android-head` | `goshell-android/core` 1.1.1 **ter-commit**, branch `android` @ `c77bfd5` |
| `android-wt` | `goshell-android/core` 1.1.2 **working tree** (perubahan belum di-commit milik agen Android) |
| `linux` | `goshell-linux/crates/goshell-core` 0.8.3, branch `linux` @ `065c935`, working tree = HEAD |

Sel: `L`/`R` = `local_changed`/`remote_outdated` hasil `merge_remote`; lalu selisih isi vault hasil
(`buka-simpan-*` terhadap sumber fixture, lainnya terhadap hasil `windows`).

| Skenario | windows | android-head | android-wt | linux |
|---|---|---|---|---|
| `buka-simpan-a` (buka, simpan ulang tanpa ubah) | identik | **6 hilang** | identik | identik |
| `gabung-kosong-a` (vault baru ← a) | L=1 R=0 | L=1 R=0 **6 hilang** | identik | identik |
| `gabung-a-b` | L=1 R=1 | L=1 R=1 **6 hilang** | identik | identik |
| `gabung-b-a` | L=1 R=1 | L=1 R=1 **6 hilang** | identik | identik |
| `buka-simpan-masa-depan` | 4 hilang | 10 hilang | 4 hilang | 4 hilang |
| `gabung-a-masa-depan` | L=0 R=0 | identik | identik | identik |
| `gabung-tanpa-audit-a` | L=0 R=0 (audit_key tidak ditulis) | identik | identik | **L=1** R=0, audit_key ditulis |
| `buka-schema-4` | `VaultTooNew {4, 3}` | sama | sama | sama |
| `gabung-a-schema-4` | `VaultTooNew {4, 3}`, vault lokal utuh | sama | sama | sama |

Ringkasan API setelah membuka `a` sama di keempat core (3 host aktif, 1 key, 1 snippet, 2 forward, 1 log, 2 DB,
1 known host, email, `api_store` 238 byte), kecuali `android-head` tidak punya API `db_meta()`.

### Hasil ulang 2026-12-10 — Windows core 1.2.0 (schema 4 fase A)

`-DirKerja D:\claude\shell\goshell-kompat-vault-kerja`. `windows` = working tree core 1.2.0 (di atas `2f7a929`); core lain
sama dengan tabel di atas (Android HEAD `c77bfd5`, Android working tree 1.1.2, Linux 0.8.3 `a64a0e3` + working tree).
Skenario baru `buka-schema-5` dan `gabung-a-schema-5` (blob schema 5 dibuat saat probe berjalan dari `sumber/a.json`).

| Skenario | windows | android-head | android-wt | linux |
|---|---|---|---|---|
| `buka-simpan-a` | identik | **6 hilang** | identik | identik |
| `gabung-kosong-a` / `gabung-a-b` / `gabung-b-a` | L=1 R=0 / L=1 R=1 / L=1 R=1 | sama, **6 hilang** | identik | identik |
| `buka-simpan-masa-depan` | 4 hilang | 10 hilang | 4 hilang | 4 hilang |
| `gabung-a-masa-depan` | L=0 R=0 | identik | identik | identik |
| `gabung-tanpa-audit-a` | **L=1** R=0 (audit_key ditulis, W3) | L=0, 1 beda (audit_key tidak ditulis) | L=0, 1 beda | identik |
| `buka-schema-4` | **identik** (diterima, fase A) | `VaultTooNew {4, 3}` | sama | sama |
| `gabung-a-schema-4` | L=1 R=0, lokal jadi schema 4 | `VaultTooNew {4, 3}`, lokal utuh (1 beda = schema tetap 3) | sama | sama |
| `buka-schema-5` | `VaultTooNew {5, 4}` | `VaultTooNew {5, 3}` | sama | sama |
| `gabung-a-schema-5` | `VaultTooNew {5, 4}`, lokal identik | `VaultTooNew {5, 3}`, lokal identik | sama | sama |

Skrip keluar 1 dengan **9 masalah**, semuanya sudah diketahui: 6 field hilang di Android 1.1.1 ter-commit (T1),
`audit_key` belum ditulis Android (A3), dan core lain belum menerima schema 4 (fase A belum di-port ke Android & Linux).
Tidak ada core yang menulis schema 4: vault schema 4 hanya muncul bila memang sudah ada di data. Setelah Android dan
Linux menerapkan fase A dan W3, kolom mereka seharusnya identik dengan `windows`.

## 3. Temuan

### T1 — Android 1.1.1 (ter-commit) membuang 6 field tanpa menaikkan schema · **tinggi**

Saat **menyimpan ulang** vault (buka vault yang tombstone-nya perlu dibersihkan, ubah apa pun, atau merge yang
mengubah lokal), core Android `c77bfd5` menulis vault tanpa:

| Jalur | Asal | Akibat bila hilang |
|---|---|---|
| `db_meta_json`, `db_meta_updated_at` | `VaultData` (diagram DB Windows/Linux) | Perangkat Windows/Linux yang masih menyimpan salinannya memulihkan sendiri (merge LWW: `db_meta_updated_at` 0 < lokal → lokal bertahan & diunggah ulang). Perangkat **baru** yang memulihkan dari cloud setelah Android mengunggah kehilangan diagram. |
| `teams[].pending_removals` | `TeamMembership` | Permintaan Admin mengeluarkan anggota (menunggu Ketua Tim) hilang bila record team versi Android menang merge (updated_at lebih baru). |
| `teams[].missing_share_syncs` | `TeamMembership` | Hitungan share hilang direset → pencabutan data team tertunda; risiko rendah. |
| `teams[].api_shared_at` | `TeamMembership` | Jadi 0 → pengaman "paket Admin lama tidak boleh menimpa koleksi API terbaru" tidak berlaku sampai diperbarui. |
| `teams[].member_snapshots[].bundle.remove_requests` | `TeamBundle` | Snapshot usulan anggota kehilangan permintaan keluarkan (tampilan baca-saja). |

`VAULT_SCHEMA` tetap 3 di semua core, sehingga Android 1.1.1 tidak menolak vault dari Windows 0.8.6 / Linux 0.8.3
dan membuang field di atas tanpa peringatan. Merge dari remote yang membawa field tak dikenal tidak terdeteksi sama
sekali (`gabung-a-masa-depan`: L=0 R=0); kehilangan baru terjadi ketika perangkat lama menulis & mengunggah.

Working tree Android (1.1.2, belum di-commit) **sudah** punya keenam field dan hasilnya identik dengan Windows di semua
skenario.

### T2 — Semua core membuang field yang tidak dikenal · **mekanisme, sedang**

`buka-simpan-masa-depan`: keempat core membuang `fitur_masa_depan_json`, `fitur_masa_depan_updated_at`,
`hosts[].fitur_host_baru`, `teams[].fitur_team_baru` (serde tanpa `deny_unknown_fields` diam-diam mengabaikan field).
Satu-satunya pengaman adalah `schema`, dan nilai `schema` di data hanya naik saat known host ditambahkan
(`push_known_host`) atau operasi Team (`team.rs`), bukan saat `set_db_meta` atau field Team baru ditulis. Menaikkan
konstanta `VAULT_SCHEMA` saja **tidak** mengubah vault yang sudah ada.

### T3 — Aturan merge sama, kecuali `audit_key` · **rendah–sedang**

Hasil merge `windows`, `android-wt`, `linux` identik untuk semua skenario: per record LWW `updated_at` (seri → lokal
bertahan), tombstone lebih baru menang dan rahasianya dibersihkan, `account_email` & `audit_key` milik lokal bila
sudah ada, `team_identity` yang `created_at`-nya lebih tua menang, `teams` per record, `api_store_json` dan
`db_meta_json` LWW per blok, `schema` = maksimum, schema 4 ditolak tanpa mengubah vault lokal.

Satu beda (`gabung-tanpa-audit-a`): bila vault lokal belum punya `audit_key` dan itu satu-satunya hal yang diambil dari
remote, Windows/Android menyalinnya ke memori tetapi `local_changed = false` sehingga **berkas tidak ditulis**; Linux
(`merge_into`, `audit_changed`) menandai dan menyimpannya. Di Windows/Android, bila aplikasi ditutup sebelum ada
penulisan lain lalu audit diaktifkan sebelum sync berikutnya, `audit_key()` membuat kunci acak baru → kunci audit dan
`recording_key()` antarperangkat bisa berbeda.

**Status 2026-12-10:** core Windows sudah memakai aturan Linux (`merge_data` → `audit_changed` ikut `local_changed`);
tes `audit_key_dari_remote_langsung_disimpan` & `audit_key_lokal_bertahan` menggantikan tes karakterisasi lama. Sejak
itu skenario `gabung-tanpa-audit-a` di uji lintas core: `windows` = `linux`, sedangkan `android-head`/`android-wt` berbeda
(L=0, audit_key tidak ditulis) sampai Android menerapkan usulan Android #3.

### T4 — Perbedaan lain di sekitar vault (dari pembacaan kode, tidak memengaruhi format)

- Linux `mutate`/`merge_data` bekerja pada salinan (`staged`) dan baru mengganti data di memori setelah `persist`
  berhasil; Windows/Android mengubah data di memori lebih dulu, jadi bila tulis gagal, memori dan disk berbeda.
- Linux `set_account_email` lewat `mutate` (ikut membersihkan tombstone); Windows/Android langsung `persist`.
- Linux `persist` memakai nama berkas sementara unik + izin 0600/0700 (Unix); Windows/Android `vault.tmp`.
- Linux sync mengunduh **semua** salinan Drive dengan nama sama (`download_all`) dan memaksa unggah bila ada >1;
  Windows/Android hanya satu.
- Android `api_store()` mengembalikan JSON mentah (tidak ada `api_store.rs`), padahal Windows & Linux menormalkan
  format lama Linux ≤ 0.8.2 saat dibaca. Isi vault tidak berubah, tetapi aplikasi Android bisa menerima format lama.
- Kode ketiga core sudah bercabang jauh (rustfmt Linux, `merge_into` terpisah), sehingga perbandingan manual sulit —
  uji ini membandingkan perilaku, bukan teks.

## 4. Perlukah menaikkan schema?

**Ya, ke 4 — tetapi hanya bersama perubahan cara `schema` dinaikkan di data dan bersama rilis Android yang sudah
mengenal field-nya.** Alasannya:

- Field `db_meta_*` dan tiga field `TeamMembership` + `TeamBundle.remove_requests` ditambahkan tanpa kenaikan schema;
  Android 1.1.1 adalah contoh nyata versi lama yang membuangnya (T1).
- Dengan schema 4, Android 1.1.1 akan menolak (`VaultTooNew`, aplikasi meminta pembaruan) alih-alih membuang data
  diam-diam. Biayanya: pengguna Android 1.1.1 tidak bisa sync sampai memperbarui aplikasi — jadi rilis Android 1.1.2
  (yang sudah lulus uji ini) harus tersedia lebih dulu atau bersamaan.
- Konstanta saja tidak cukup (T2): titik tulis data baru harus menaikkan `d.schema` (mis. `set_db_meta`, penulisan
  `pending_removals`/`api_shared_at`), atau `persist` selalu menulis `schema = max(schema, VAULT_SCHEMA)` (lebih aman,
  tetapi langsung mengunci semua perangkat lama begitu satu perangkat baru menyimpan).

Bila keputusan bersama adalah **tidak** menaikkan schema, minimal rilis Android 1.1.2 secepatnya dan catat bahwa
Android ≤ 1.1.1 merusak data diagram DB & Team bila dipakai bersama Windows ≥ 0.8.x / Linux ≥ 0.8.3.

## 5. Usulan perbaikan per platform (✅ = sudah dikerjakan; status 2026-12-10)

### Windows (`goshell/core`)
1. ✅ (2026-12-10, doc `VAULT_SCHEMA` & CLAUDE.md) Aturan tertulis di `model.rs`/CLAUDE.md: setiap field baru di `VaultData` atau record tersinkron → naikkan
   `VAULT_SCHEMA` **dan** naikkan `d.schema` di titik tulis data itu; tambahkan field ke
   `tests/fixtures/vault_kompat/sumber/a.json` (tes `fixture_mencakup_semua_field_vault` sudah menjaga bagian ini).
2. ✅ Fase A (2026-12-10, core 1.2.0): `VAULT_SCHEMA = 4`, titik tulis memakai `SCHEMA_KNOWN_HOSTS`/`SCHEMA_TEAM` (= 3),
   tes `fase_a_*` (vault.rs, team.rs) + `schema_4_diterima_fase_a`/`fase_a_tulis_tidak_pernah_menulis_schema_4`
   (compat_vault.rs), probe `buka-schema-5`/`gabung-a-schema-5`.
   ✅ Fase B (2026-12-11): `SCHEMA_DB_META` (`set_db_meta`) dan `SCHEMA_TEAM_SYNC` (`pending_removals`,
   `missing_share_syncs`, `api_shared_at`) = 4; operasi lain tetap menulis ≤ 3. `remove_requests` hanya ada di paket
   Team (`member.goshell`), tidak di vault. Tes `fase_b_*` (vault.rs, team.rs) + `schema_4_diterima`/
   `fase_b_hanya_set_db_meta_menulis_schema_4` (compat_vault.rs). Syarat mulai terpenuhi: fase A sudah ada di ketiga
   platform dan semua perangkat pengguna sudah memakainya.
3. ✅ (2026-12-10) `merge_data`: penyalinan `audit_key` dihitung sebagai `local_changed` (sama dengan Linux); tes
   karakterisasi lama diganti `audit_key_dari_remote_langsung_disimpan` + `audit_key_lokal_bertahan`.
4. ✅ (2026-12-10) Pola `staged` Linux untuk `mutate`/`merge_data`/`adopt_remote` dan semua penulisan langsung di
   `vault.rs` (memori & kunci aktif tidak berubah bila tulis gagal); tes `vault::tests::tulis_gagal_memori_tidak_berubah`.
5. Jangka panjang: pertahankan field tak dikenal di tingkat `VaultData` (`#[serde(flatten)] extra: Map<String, Value>`,
   tidak diekspor UniFFI) agar versi lama tidak membuang blok data baru tingkat atas; field baru **di dalam** record
   tetap butuh kenaikan schema karena merge per record mengganti record utuh.
6. Jalankan `scripts\uji-kompat-vault.ps1` sebelum setiap rilis yang menyentuh `model.rs`/`team.rs`/`vault.rs`.

### Android (`goshell-android/core`, dikerjakan agen Android)
1. Commit & rilis perubahan working tree 1.1.2 (`model.rs` `db_meta_*`, `team.rs` `pending_removals`,
   `missing_share_syncs`, `api_shared_at`, `remove_requests`) — terbukti identik dengan Windows pada uji ini.
2. Ikut kenaikan schema 4 (§4) dan tampilkan pesan "perbarui aplikasi" yang jelas untuk `VaultTooNew`.
3. Samakan aturan `audit_key` di `merge_data` (Windows #3).
4. Port `api_store.rs` (normalisasi) agar `api_store()` sama dengan Windows/Linux.

### Linux (`goshell-linux/crates/goshell-core`)
1. Format & aturan merge sudah identik dengan Windows; perilaku `audit_key` Linux adalah yang diusulkan menjadi standar.
2. Ikut kenaikan schema 4 (§4) dengan titik naik yang sama.
3. Usulkan pola `staged` dan sync multi-salinan Drive ke Windows/Android (atau catat sebagai perbedaan disengaja).
4. Kurangi percabangan: bagian model/vault/team sebaiknya dipindah ke satu crate bersama atau minimal dijaga identik
   (format rustfmt yang sama), dengan uji ini sebagai gerbang.

## 6. Batasan uji

- Ketiga core dibangun & dijalankan di Windows x86_64; logika format (serde/argon2/XChaCha20) tidak bergantung
  platform, tetapi APK/AppImage tidak diuji langsung.
- Android HEAD diuji dari `git archive`, bukan dari APK rilis 1.1.1.
- Hanya API publik yang sama di semua core yang dipakai probe; jalur sync (unggah/unduh Nextcloud/Drive) dan operasi
  Team tidak dijalankan — dampaknya dianalisis dari kode (T1, T4).
- Belum ada CI; uji lintas core dijalankan manual.
