//! AGEN-AI — Agen AI di terminal (docs/RENCANA-AGEN-AI.md di repo Windows, §0.2 untuk Linux).
//! Kebijakan perintah, teks eksekusi, dan penyaring rahasia ada di core (`goshell_core::ai`); di sini bagian khusus
//! aplikasi Linux: bridge Unix socket untuk `goshell-bridge`, verifikasi proses, lalu hub & peluncur agen.
// Bridge belum disambungkan ke hub/UI (bagian berikutnya Tahap 5).
#![allow(dead_code)]

pub mod bridge;
pub mod proctree;
