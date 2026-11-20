#!/bin/sh
# Buat CA uji + sertifikat server PostgreSQL (SAN: localhost, goshell-pg). Dijalankan di container alpine.
set -e
cd /out
apk add --no-cache openssl >/dev/null
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=GoShell Uji CA" -keyout ca.key -out ca.crt 2>/dev/null
openssl req -newkey rsa:2048 -nodes -subj "/CN=localhost" -keyout server.key -out server.csr 2>/dev/null
printf "subjectAltName=DNS:localhost,DNS:goshell-pg,IP:127.0.0.1\n" > san.ext
openssl x509 -req -in server.csr -CA ca.crt -CAkey ca.key -CAcreateserial -days 2 -extfile san.ext -out server.crt 2>/dev/null
# CA lain (tidak menandatangani server) untuk uji CA yang salah
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=CA Lain" -keyout other.key -out other-ca.crt 2>/dev/null
echo "sertifikat dibuat"
