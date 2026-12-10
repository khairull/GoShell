//! Agen AI di terminal (docs/RENCANA-AGEN-AI.md di repo Windows): kebijakan perintah, teks eksekusi, dan penyaringan
//! rahasia. Dipindah dari C# (GoShell Windows 0.8.5, `Agent/AgentPolicy.cs`, `AgentText.cs`, `SecretRedact.cs`,
//! `Core/CommandSafety.cs`, `Core/LogRedact.cs`) ke core Rust agar menjadi satu sumber untuk semua platform (§0.2).
//! Modul ini tidak menyentuh vault atau format data sinkron: konfigurasi agen bersifat lokal per perangkat (§8).

pub mod policy;
pub mod redact;
pub mod text;

#[cfg(test)]
mod tests;
