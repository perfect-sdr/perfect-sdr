#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Tries crates/tailnet with a real Headscale server on this computer, which nobody else can reach. Nothing of it stays.
# Needs headscale (go install github.com/juanfont/headscale/cmd/headscale@latest) and openssl. Usage: crates/tailnet/tests/headscale.sh
set -euo pipefail
cd "$(dirname "$0")/../../.."
work=$(mktemp -d)
trap 'kill "${server:-}" 2>/dev/null || true; rm -rf "$work"' EXIT

key() { openssl req "$@" -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes 2>/dev/null; }
key -x509 -keyout "$work/ca.key" -out "$work/ca.pem" -days 2 -subj "/CN=Test"
key -keyout "$work/key.pem" -out "$work/ask.pem" -subj "/CN=localhost"
printf 'subjectAltName=DNS:localhost\nbasicConstraints=CA:FALSE\n' > "$work/more"
openssl x509 -req -in "$work/ask.pem" -CA "$work/ca.pem" -CAkey "$work/ca.key" -CAcreateserial -days 2 \
  -extfile "$work/more" -out "$work/cert.pem" 2>/dev/null

cat > "$work/config.yaml" <<EOF
server_url: https://localhost:18443
listen_addr: 127.0.0.1:18443
metrics_listen_addr: 127.0.0.1:19443
grpc_listen_addr: 127.0.0.1:15443
tls_cert_path: $work/cert.pem
tls_key_path: $work/key.pem
noise: {private_key_path: $work/noise.key}
prefixes: {v4: 100.64.0.0/10, v6: "fd7a:115c:a1e0::/48", allocation: sequential}
derp:
  server:
    enabled: true
    region_id: 999
    region_code: own
    region_name: Own
    verify_clients: false
    stun_listen_addr: 127.0.0.1:13478
    private_key_path: $work/derp.key
    automatically_add_embedded_derp_region: true
    ipv4: 127.0.0.1
  urls: []
  paths: []
  auto_update_enabled: false
disable_check_updates: true
database: {type: sqlite, sqlite: {path: $work/db.sqlite}}
dns: {magic_dns: true, base_domain: home.example, override_local_dns: false, nameservers: {global: []}}
unix_socket: $work/hs.sock
unix_socket_permission: "0770"
EOF
headscale -c "$work/config.yaml" serve > "$work/server.log" 2>&1 &
server=$!
for _ in $(seq 50); do [ -S "$work/hs.sock" ] && break; sleep 0.1; done
headscale -c "$work/config.yaml" users create me > /dev/null

HEADSCALE_CONFIG_FILE="$work/config.yaml" SSL_CERT_FILE="$work/ca.pem" \
  cargo test -p perfect-sdr-tailnet --test headscale -- --ignored --nocapture || { tail -20 "$work/server.log"; exit 1; }
