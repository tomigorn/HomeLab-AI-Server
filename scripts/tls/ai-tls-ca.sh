#!/usr/bin/env bash
# ai-tls-ca.sh — the small private CA for TLS between fastpi and ai-server (README "Backend TLS").
# The CA lives on fastpi in /root/ai-tls-ca (root only); run every step with sudo there:
#   sudo bash ai-tls-ca.sh init   /root/ai-tls-ca              CA key + cert (EC P-256, 10 years), once
#   sudo bash ai-tls-ca.sh server /root/ai-tls-ca <out>        ai-server's cert (ai-server.lan, ai-server, 192.168.1.196; 396 days)
#   sudo bash ai-tls-ca.sh client /root/ai-tls-ca <name> <out> client cert CN=<name> (traefik, waker, ai-stats; 396 days)
#   bash ai-tls-ca.sh expiry <dir>                             end dates of the certs in <dir>
# <out> gets <name>.crt, <name>.key (600) and ca.crt; the CA key never leaves the CA dir.
set -euo pipefail

SERVER_SANS="DNS:ai-server.lan,DNS:ai-server,IP:192.168.1.196"
CA_DAYS=3650
LEAF_DAYS=396

usage() { sed -n '3,7p' "$0" | sed 's/^# //' >&2; exit 2; }

leaf() { # ca out name eku sans cn
  local ca=$1 out=$2 name=$3 eku=$4 sans=$5 cn=${6:-$3}
  [ -f "$ca/ca.key" ] || { echo "no CA in $ca (run init)" >&2; exit 1; }
  install -d -m 700 "$out"
  local ext; ext=$(mktemp)
  { echo "basicConstraints=critical,CA:FALSE"
    echo "keyUsage=critical,digitalSignature"
    echo "extendedKeyUsage=$eku"
    echo "subjectKeyIdentifier=hash"
    echo "authorityKeyIdentifier=keyid"
    if [ -n "$sans" ]; then echo "subjectAltName=$sans"; fi; } > "$ext"
  (umask 077; openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$out/$name.key")
  openssl req -new -key "$out/$name.key" -subj "/O=HomeLab AI/CN=$cn" -out "$out/$name.csr"
  openssl x509 -req -in "$out/$name.csr" -CA "$ca/ca.crt" -CAkey "$ca/ca.key" -CAcreateserial \
    -days "$LEAF_DAYS" -sha256 -extfile "$ext" -out "$out/$name.crt"
  rm -f "$out/$name.csr" "$ext"
  chmod 600 "$out/$name.key"; chmod 644 "$out/$name.crt"
  install -m 644 "$ca/ca.crt" "$out/ca.crt"
  echo "issued $out/$name.crt ($(openssl x509 -in "$out/$name.crt" -noout -enddate))"
}

case "${1:-}" in
  init)
    ca=${2:?CA dir}
    [ -e "$ca/ca.key" ] && { echo "CA already exists in $ca, not overwriting" >&2; exit 1; }
    install -d -m 700 "$ca"
    (umask 077; openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$ca/ca.key")
    openssl req -x509 -new -key "$ca/ca.key" -sha256 -days "$CA_DAYS" -subj "/O=HomeLab AI/CN=HomeLab AI backend CA" \
      -addext "basicConstraints=critical,CA:TRUE,pathlen:0" -addext "keyUsage=critical,keyCertSign,cRLSign" -out "$ca/ca.crt"
    chmod 600 "$ca/ca.key"
    echo "CA created in $ca"
    ;;
  server) leaf "${2:?CA dir}" "${3:?out dir}" server serverAuth "$SERVER_SANS" ai-server.lan ;;
  client)
    [[ "${3:-}" =~ ^[a-z][a-z0-9-]{0,30}$ ]] || { echo "client name: lowercase letters, digits, -" >&2; exit 2; }
    leaf "${2:?CA dir}" "${4:?out dir}" "$3" clientAuth ""
    ;;
  expiry)
    for c in "${2:?dir}"/*.crt; do printf '%s\t%s\n' "$(basename "$c")" "$(openssl x509 -in "$c" -noout -enddate | cut -d= -f2)"; done
    ;;
  *) usage ;;
esac
