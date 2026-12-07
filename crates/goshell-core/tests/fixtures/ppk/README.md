# Contoh kunci uji PuTTY .ppk

Kunci uji publik (bukan rahasia) dari crate `ssh-key` 0.7.0-rc.12 (`tests/examples`, lisensi Apache-2.0 OR MIT).
Berkas `.ppk` dibuat oleh PuTTYgen asli dari kunci OpenSSH dengan nama yang sama; passphrase berkas `_enc`: `123`.

- `id_ed25519_enc.ppk` — PPK v3, aes256-cbc + Argon2
- `id_ecdsa_p256_enc.ppk` — PPK v3, aes256-cbc + Argon2
- `id_rsa_3072_enc.ppk2` — PPK v2, aes256-cbc (MAC HMAC-SHA1)

Dipakai oleh unit test `keys::tests` di `core/src/keys.rs`.
