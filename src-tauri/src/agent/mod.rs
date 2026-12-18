//! AGEN-AI — Agen AI di terminal (docs/RENCANA-AGEN-AI.md di repo Windows, §0.2 untuk Linux).
//! Kebijakan perintah, teks eksekusi, dan penyaring rahasia ada di core (`goshell_core::ai`); di sini bagian khusus
//! aplikasi Linux: bridge Unix socket untuk `goshell-bridge`, verifikasi proses, lalu hub & peluncur agen.
// Peluncur agen & UI menyusul (Tahap 5); sebagian API belum dipakai.
#![allow(dead_code)]

pub mod bridge;
pub mod glue;
pub mod hub;
pub mod hub_shots;
pub mod launcher;
pub mod proctree;
pub mod servers;
pub mod stream;
