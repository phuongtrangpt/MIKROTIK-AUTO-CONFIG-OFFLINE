#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
temp_dir=$(mktemp -d)
trap 'rm -rf -- "$temp_dir"' EXIT
openssl req -x509 -newkey rsa:2048 -noenc -days 1 -subj /CN=localhost \
  -addext 'subjectAltName=DNS:localhost' \
  -keyout "$temp_dir/server-key.pem" -out "$temp_dir/server.pem" 2>"$temp_dir/keygen.log"
openssl pkcs12 -export -inkey "$temp_dir/server-key.pem" -in "$temp_dir/server.pem" \
  -passout pass:lab-only -out "$temp_dir/server.p12"
STUDIO_TEST_CA="$temp_dir/server.pem" STUDIO_TEST_PKCS12="$temp_dir/server.p12" \
  cargo test --manifest-path src-tauri/routeros/Cargo.toml api_ssl_validates_identity -- --ignored

# Chứng chỉ giống Bước 1: CA riêng (ECDSA P-256) ký chứng chỉ server có SAN là địa chỉ IP.
ec=(-newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -noenc -days 1)
for name in ca other; do
  openssl req -x509 "${ec[@]}" -subj "/CN=studio-$name" \
    -addext 'basicConstraints=critical,CA:TRUE' -addext 'keyUsage=critical,keyCertSign' \
    -keyout "$temp_dir/$name-key.pem" -out "$temp_dir/$name.pem" 2>>"$temp_dir/keygen.log"
done
openssl req "${ec[@]}" -subj /CN=127.0.0.1 -keyout "$temp_dir/leaf-key.pem" \
  -out "$temp_dir/leaf.csr" 2>>"$temp_dir/keygen.log"
printf 'subjectAltName=IP:127.0.0.1\nkeyUsage=digitalSignature\nextendedKeyUsage=serverAuth\n' > "$temp_dir/leaf.ext"
openssl x509 -req -days 1 -in "$temp_dir/leaf.csr" -CA "$temp_dir/ca.pem" -CAkey "$temp_dir/ca-key.pem" \
  -CAcreateserial -extfile "$temp_dir/leaf.ext" -out "$temp_dir/leaf.pem" 2>>"$temp_dir/keygen.log"
openssl pkcs12 -export -inkey "$temp_dir/leaf-key.pem" -in "$temp_dir/leaf.pem" \
  -passout pass:lab-only -out "$temp_dir/leaf.p12"
STUDIO_TEST_CA="$temp_dir/ca.pem" STUDIO_TEST_OTHER_CA="$temp_dir/other.pem" STUDIO_TEST_PKCS12="$temp_dir/leaf.p12" \
  cargo test --manifest-path src-tauri/routeros/Cargo.toml pinned_api_ssl_trusts -- --ignored
