//! Perkiraan kekuatan master password (murni, diuji unit). Port 1:1 dari `PasswordStrength.cs` (branch windows,
//! e3eba2b) agar hasilnya sama di semua platform. Estimasi entropi per karakter dari jenis karakter yang dipakai,
//! dikurangi pola yang mudah ditebak: kata umum (juga versi leet, mis. p4ssw0rd), urutan (abc, 123, qwerty),
//! karakter berulang, dan tahun. Hanya petunjuk di UI — aturan wajib tetap minimal 10 karakter.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Strength {
    /// 0 = Sangat lemah … 4 = Sangat kuat.
    pub score: u8,
    pub bits: f64,
    /// Kosong untuk password kosong.
    pub label: String,
    /// Petunjuk perbaikan, terpenting dulu (UI menampilkan yang pertama).
    pub hints: Vec<String>,
}

pub const LABELS: [&str; 5] = ["Sangat lemah", "Lemah", "Cukup", "Kuat", "Sangat kuat"];

/// Kata yang sering dipakai sebagai (bagian) password; dicocokkan pada teks huruf kecil yang sudah dinormalkan dari leet.
const COMMON: &[&str] = &[
    "password",
    "passwd",
    "pass",
    "sandi",
    "katasandi",
    "rahasia",
    "admin",
    "administrator",
    "root",
    "user",
    "login",
    "welcome",
    "selamat",
    "qwerty",
    "asdf",
    "zxcv",
    "letmein",
    "iloveyou",
    "sayang",
    "cinta",
    "bismillah",
    "indonesia",
    "jakarta",
    "gorontalo",
    "goshell",
    "master",
    "vault",
    "server",
    "ubuntu",
    "linux",
    "windows",
    "dragon",
    "monkey",
    "football",
    "sepakbola",
    "sunshine",
    "princess",
    "abc",
    "test",
    "testing",
    "default",
    "changeme",
    "secret",
];

const ROWS: &[&str] = &[
    "qwertyuiop",
    "asdfghjkl",
    "zxcvbnm",
    "1234567890",
    "abcdefghijklmnopqrstuvwxyz",
];

/// Huruf kecil 1:1 (setara `ToLowerInvariant` per karakter: panjang tidak berubah).
fn lower(c: char) -> char {
    let mut it = c.to_lowercase();
    match (it.next(), it.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

/// Huruf kecil + leet umum dikembalikan ke huruf (p4ssw0rd → password). Panjang tetap sama.
fn normalize(p: &[char]) -> Vec<char> {
    p.iter()
        .map(|&c| match lower(c) {
            '4' | '@' => 'a',
            '3' => 'e',
            '1' | '!' | '|' => 'i',
            '0' => 'o',
            '5' | '$' => 's',
            '7' => 't',
            l => l,
        })
        .collect()
}

fn mark(weak: &mut [bool], start: usize, len: usize) -> bool {
    if weak[start..start + len].iter().all(|&w| w) {
        return false;
    }
    weak[start..start + len].iter_mut().for_each(|w| *w = true);
    true
}

fn sequence_len(s: &[char], i: usize) -> usize {
    let mut best = 0;
    for row in ROWS {
        let fwd: Vec<char> = row.chars().collect();
        let rev: Vec<char> = fwd.iter().rev().copied().collect();
        for r in [&fwd, &rev] {
            let Some(at) = r.iter().position(|&c| c == s[i]) else {
                continue;
            };
            let mut n = 1;
            while i + n < s.len() && at + n < r.len() && s[i + n] == r[at + n] {
                n += 1;
            }
            best = best.max(n);
        }
    }
    best
}

pub fn evaluate(password: &str) -> Strength {
    let p: Vec<char> = password.chars().collect();
    if p.is_empty() {
        return Strength {
            score: 0,
            bits: 0.0,
            label: String::new(),
            hints: vec![],
        };
    }

    let has_lower = p.iter().any(|c| c.is_ascii_lowercase());
    let has_upper = p.iter().any(|c| c.is_ascii_uppercase());
    let has_digit = p.iter().any(|c| c.is_ascii_digit());
    let has_symbol = p
        .iter()
        .any(|&c| (c as u32) < 128 && !c.is_ascii_alphanumeric());
    let has_other = p.iter().any(|&c| (c as u32) >= 128);
    let pool = [
        (has_lower, 26),
        (has_upper, 26),
        (has_digit, 10),
        (has_symbol, 33),
        (has_other, 100),
    ]
    .iter()
    .filter(|x| x.0)
    .map(|x| x.1)
    .sum::<u32>();
    let per_char = f64::from(pool.max(2)).log2();

    // Tandai karakter yang termasuk pola mudah ditebak; tiap pola dihitung sebagai satu "token" bernilai kecil
    let norm = normalize(&p);
    let lower_raw: Vec<char> = p.iter().map(|&c| lower(c)).collect();
    let mut weak = vec![false; p.len()];
    let mut patterns = 0u32;
    let (mut common, mut sequence, mut repeat, mut year) = (false, false, false, false);

    let mut words: Vec<&str> = COMMON.to_vec();
    words.sort_by_key(|w| std::cmp::Reverse(w.len())); // stabil, seperti OrderByDescending
    for w in words {
        let w: Vec<char> = w.chars().collect();
        if w.len() > norm.len() {
            continue;
        }
        for i in 0..=norm.len() - w.len() {
            if norm[i..i + w.len()] == w[..] && mark(&mut weak, i, w.len()) {
                patterns += 1;
                common = true;
            }
        }
    }

    let mut i = 0;
    while i + 2 < p.len() {
        // Berulang: aaa / 111
        let mut j = i;
        while j + 1 < p.len() && lower(p[j + 1]) == lower(p[i]) {
            j += 1;
        }
        if j - i >= 2 && mark(&mut weak, i, j - i + 1) {
            patterns += 1;
            repeat = true;
            i = j + 1;
            continue;
        }
        // Urutan maju/mundur pada abjad, angka, atau baris keyboard: abc, 321, qwe
        let len = sequence_len(&lower_raw, i);
        if len >= 3 && mark(&mut weak, i, len) {
            patterns += 1;
            sequence = true;
            i += len;
            continue;
        }
        i += 1;
    }

    for i in 0..p.len().saturating_sub(3) {
        let four = &p[i..i + 4];
        if (four[..2] == ['1', '9'] || four[..2] == ['2', '0'])
            && four.iter().all(|c| c.is_ascii_digit())
            && mark(&mut weak, i, 4)
        {
            patterns += 1;
            year = true;
        }
    }

    let strong = weak.iter().filter(|w| !**w).count();
    let bits = strong as f64 * per_char + f64::from(patterns) * 8.0; // satu pola tebakan ≈ 8 bit
    let mut score: u8 = match bits {
        b if b < 35.0 => 0,
        b if b < 50.0 => 1,
        b if b < 65.0 => 2,
        b if b < 80.0 => 3,
        _ => 4,
    };
    if p.len() < 10 {
        score = score.min(1);
    }

    let mut hints = vec![];
    if common {
        hints.push(
            "Hindari kata umum (password, admin, nama tempat), juga bila huruf diganti angka.",
        );
    }
    if sequence {
        hints.push("Hindari urutan seperti abc, 123, atau qwerty.");
    }
    if repeat {
        hints.push("Hindari karakter berulang seperti aaa atau 111.");
    }
    if year {
        hints.push("Hindari tahun (mis. 1990, 2026).");
    }
    if score < 3 {
        if p.len() < 16 {
            hints.push("Cara paling efektif: perpanjang — mis. 4–5 kata acak dipisah tanda (16+ karakter).");
        }
        let kinds = [has_lower, has_upper, has_digit, has_symbol || has_other]
            .iter()
            .filter(|x| **x)
            .count();
        if kinds < 3 {
            hints.push("Campur huruf besar, angka, dan simbol.");
        }
    }
    Strength {
        score,
        bits: (bits * 10.0).round_ties_even() / 10.0,
        label: LABELS[score as usize].to_string(),
        hints: hints.into_iter().map(String::from).collect(),
    }
}

/// Indikator kekuatan untuk UI (buat vault & ganti master password). Tidak menyimpan apa pun.
#[tauri::command]
pub fn password_strength(password: String) -> Strength {
    evaluate(&password)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Tes acuan sama dengan GoShell.Tests/PasswordStrengthTests.cs (Windows)
    fn score(pw: &str, min: u8, max: u8) {
        let r = evaluate(pw);
        assert!(
            (min..=max).contains(&r.score),
            "\"{pw}\": skor {} ({}, {} bit), harap {min}..{max}",
            r.score,
            r.label,
            r.bits
        );
    }

    #[test]
    fn kosong_tanpa_label() {
        let r = evaluate("");
        assert_eq!((r.score, r.label.as_str(), r.hints.len()), (0, "", 0));
    }

    #[test]
    fn pola_umum_dinilai_lemah() {
        score("password123", 0, 1);
        score("P@ssw0rd2026", 0, 1);
        score("qwertyuiop", 0, 1);
        score("aaaaaaaaaaaa", 0, 0);
        score("1234567890", 0, 0);
        score("Gorontalo2026!", 0, 2);
    }

    #[test]
    fn pendek_maksimal_lemah() {
        score("Xk9#mQ2!", 0, 1);
    }

    #[test]
    fn acak_atau_frasa_panjang_kuat() {
        score("Xk9#mQ2!vR7$wL", 3, 4);
        score("kuda-merah-sepeda-awan-77", 3, 4);
        score("T7#pz!Lw0q@N4vB9xr", 4, 4);
    }

    #[test]
    fn petunjuk_menyebut_pola() {
        let r = evaluate("admin12345");
        assert!(r.hints[0].contains("kata umum"), "{:?}", r.hints);
        assert!(evaluate("Xk9#mQ2!vR7$wL").hints.is_empty());
    }
}
