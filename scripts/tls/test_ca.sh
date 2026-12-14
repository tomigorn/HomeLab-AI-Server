#!/usr/bin/env bash
# Tests ai-tls-ca.sh in a throwaway directory (no root needed). Run: bash scripts/tls/test_ca.sh
set -uo pipefail
here="$(dirname "$(readlink -f "$0")")"
t=$(mktemp -d)
trap 'rm -r -- "$t"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
ca=$t/ca out=$t/out

bash "$here/ai-tls-ca.sh" init "$ca" >/dev/null 2>&1 || bad "init exits 0"
[ "$(stat -c %a "$ca")" = 700 ] && ok "CA dir 700" || bad "CA dir mode $(stat -c %a "$ca")"
[ "$(stat -c %a "$ca/ca.key")" = 600 ] && ok "CA key 600" || bad "CA key mode"
openssl x509 -in "$ca/ca.crt" -noout -ext basicConstraints 2>/dev/null | grep -q 'CA:TRUE' && ok "CA cert is a CA" || bad "CA basicConstraints"
openssl x509 -in "$ca/ca.crt" -noout -ext basicConstraints 2>/dev/null | grep -q 'pathlen:0' && ok "CA pathlen 0" || bad "CA pathlen"
bash "$here/ai-tls-ca.sh" init "$ca" >/dev/null 2>&1 && bad "second init refuses to overwrite" || ok "second init refuses to overwrite"

bash "$here/ai-tls-ca.sh" server "$ca" "$out" >/dev/null 2>&1 || bad "server exits 0"
openssl verify -CAfile "$ca/ca.crt" -purpose sslserver "$out/server.crt" >/dev/null 2>&1 && ok "server cert verifies (serverAuth)" || bad "server cert verify"
openssl verify -CAfile "$ca/ca.crt" -purpose sslclient "$out/server.crt" >/dev/null 2>&1 && bad "server cert is not a client cert" || ok "server cert is not a client cert"
san=$(openssl x509 -in "$out/server.crt" -noout -ext subjectAltName 2>/dev/null)
for s in DNS:ai-server.lan DNS:ai-server "IP Address:192.168.1.196"; do grep -q "$s" <<<"$san" && ok "SAN $s" || bad "SAN $s missing"; done
[ "$(stat -c %a "$out/server.key")" = 600 ] && ok "server key 600" || bad "server key mode"
cmp -s "$out/ca.crt" "$ca/ca.crt" && ok "ca.crt copied next to the cert" || bad "ca.crt not copied"
[ -e "$out/ca.key" ] && bad "CA key leaked into out dir" || ok "CA key stays in the CA dir"

bash "$here/ai-tls-ca.sh" client "$ca" traefik "$out" >/dev/null 2>&1 || bad "client exits 0"
openssl verify -CAfile "$ca/ca.crt" -purpose sslclient "$out/traefik.crt" >/dev/null 2>&1 && ok "client cert verifies (clientAuth)" || bad "client cert verify"
openssl verify -CAfile "$ca/ca.crt" -purpose sslserver "$out/traefik.crt" >/dev/null 2>&1 && bad "client cert is not a server cert" || ok "client cert is not a server cert"
openssl x509 -in "$out/traefik.crt" -noout -subject | grep -q 'CN *= *traefik' && ok "client CN = name" || bad "client CN"
bash "$here/ai-tls-ca.sh" client "$ca" 'bad name' "$out" >/dev/null 2>&1 && bad "client name checked" || ok "client name checked"
days=$(( ( $(date -d "$(openssl x509 -in "$out/server.crt" -noout -enddate | cut -d= -f2)" +%s) - $(date +%s) ) / 86400 ))
[ "$days" -ge 395 ] && [ "$days" -le 397 ] && ok "server cert valid ~396 days" || bad "server cert valid $days days"

exp=$(bash "$here/ai-tls-ca.sh" expiry "$out" 2>/dev/null); grep -q "server.crt" <<<"$exp" && ok "expiry lists certs" || bad "expiry output"
openssl x509 -in "$out/server.crt" -noout -subject | grep -q "CN *= *ai-server.lan" && ok "server CN ai-server.lan" || bad "server CN"
bash "$here/ai-tls-ca.sh" >/dev/null 2>&1 && bad "no args fails" || ok "no args fails"

[ $fail = 0 ] && echo "all ok" || { echo FAILED; exit 1; }
