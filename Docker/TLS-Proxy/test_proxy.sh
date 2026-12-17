#!/usr/bin/env bash
# Runs the TLS proxy (image, nginx.conf and container options as in docker-compose.yaml) against fake upstreams on a throwaway network and checks who may reach what.
# Needs docker and openssl; on fastpi: bash Docker/TLS-Proxy/test_proxy.sh
set -uo pipefail
here="$(dirname "$(readlink -f "$0")")"
ca_sh="$here/../../scripts/tls/ai-tls-ca.sh"
image=$(sed -n 's/^ *image: *\(nginxinc[^ ]*\).*/\1/p' "$here/docker-compose.yaml")
net=tlsproxy-test-$$
SUB=${TEST_SUBNET:-10.250.250}   # the real 172.30.10.0/24 may be taken on the test host
t=$(mktemp -d)
cleanup() {
  docker rm -f "$net-proxy" "$net-up10" "$net-up11" "$net-up12" "$net-up13" "$net-up20" >/dev/null 2>&1
  docker network rm "$net" >/dev/null 2>&1
  rm -r -- "$t"
}
trap cleanup EXIT
fail=0

bash "$ca_sh" init "$t/ca" >/dev/null 2>&1
bash "$ca_sh" server "$t/ca" "$t/c" >/dev/null 2>&1
for n in traefik waker ai-stats other; do bash "$ca_sh" client "$t/ca" "$n" "$t/c" >/dev/null 2>&1; done
bash "$ca_sh" init "$t/ca2" >/dev/null 2>&1
bash "$ca_sh" client "$t/ca2" traefik "$t/foreign" >/dev/null 2>&1
chmod 644 "$t/c/server.key"; chmod 755 "$t/c"

sed "s/172\.30\.10\./$SUB./g" "$here/nginx.conf" > "$t/nginx.conf"
docker network create --internal --subnet "$SUB.0/24" "$net" >/dev/null || { echo "FAIL network"; exit 1; }
fake='import http.server,sys
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        n=int(self.headers.get("Content-Length") or 0)
        while n > 0: n -= len(self.rfile.read(min(n, 65536)))
        b=("%s %s %s cn=%s" % (sys.argv[1], self.path, self.headers.get("Host"), self.headers.get("X-Queue-Client"))).encode()
        self.send_response(200); self.send_header("Content-Length",str(len(b))); self.end_headers(); self.wfile.write(b)
    do_POST=do_GET
    def log_message(self,*a): pass
http.server.ThreadingHTTPServer(("",int(sys.argv[2])),H).serve_forever()'
up() { docker run -d --name "$net-up$1" --network "$net" --ip "$SUB.$1" python:3.13-alpine python -c "$fake" "$2" "$3" >/dev/null; }
up 10 llama 8080; up 11 webui 8080; up 12 dcgm 9400; up 13 aistatus 8090; up 20 webvpn 8089
docker run -d --name "$net-proxy" --network "$net" --ip "$SUB.30" --user 101:101 --read-only --tmpfs /tmp --cap-drop ALL \
  --security-opt no-new-privileges:true -e NGINX_ENTRYPOINT_QUIET_LOGS=1 \
  -v "$t/nginx.conf:/etc/nginx/nginx.conf:ro" -v "$t/c/server.crt:/tls/server.crt:ro" -v "$t/c/server.key:/tls/server.key:ro" -v "$t/c/ca.crt:/tls/ca.crt:ro" \
  "$image" >/dev/null || { echo "FAIL proxy start"; exit 1; }
for _ in $(seq 50); do [ "$(docker inspect -f '{{.State.Running}}' "$net-proxy")" = true ] && docker exec "$net-proxy" wget -q -O /dev/null http://127.0.0.1:8081/healthz 2>/dev/null && break; sleep 0.2; done
docker exec "$net-proxy" wget -q -O /dev/null http://127.0.0.1:8081/healthz && echo "ok   healthcheck" || { echo "FAIL healthcheck"; docker logs "$net-proxy" 2>&1 | tail -5; fail=1; }

# expect <name> <client|none|foreign> <port> <path> <code> [body-substring]
expect() {
  local name=$1 who=$2 port=$3 path=$4 want=$5 sub=${6:-} args=()
  case $who in
    none) ;;
    foreign) args=(--cert "$t/foreign/traefik.crt" --key "$t/foreign/traefik.key") ;;
    *) args=(--cert "$t/c/$who.crt" --key "$t/c/$who.key") ;;
  esac
  local out code
  out=$(curl -s -w '\n%{http_code}' --max-time 5 --cacert "$t/c/ca.crt" --resolve "ai-server.lan:$port:$SUB.30" "${args[@]}" "https://ai-server.lan:$port$path")
  code=${out##*$'\n'}
  if [ "$code" = "$want" ] && { [ -z "$sub" ] || grep -qF -- "$sub" <<<"$out"; }; then echo "ok   $name"; else echo "FAIL $name: got $code ${out%$'\n'*}"; fail=1; fi
}
expect "no client cert refused" none 3443 / 400
expect "foreign CA refused" foreign 3443 / 400
expect "traefik -> Open WebUI, Host kept" traefik 3443 /c/1 200 "webui /c/1 ai-server.lan:3443"
expect "waker -> Open WebUI /health" waker 3443 /health 200 "webui /health"
expect "waker not -> Open WebUI pages" waker 3443 / 403
expect "ai-stats not -> Open WebUI" ai-stats 3443 /health 403
expect "unknown CN not -> Open WebUI" other 3443 /health 403
expect "traefik -> usage status" traefik 3443 /ai-status 200 "aistatus /ai-status"
expect "usage status only exact path" traefik 3443 /ai-status/x 200 "webui /ai-status/x"
expect "waker not -> usage status" waker 3443 /ai-status 403
expect "unknown CN not -> usage status" other 3443 /ai-status 403
expect "traefik -> llama API" traefik 8443 /v1/chat/completions 200 "llama /v1/chat/completions"
expect "waker -> llama /v1/models" waker 8443 /v1/models 200 "llama /v1/models"
expect "ai-stats -> llama /metrics" ai-stats 8443 "/metrics?model=x" 200 "llama /metrics?model=x"
expect "ai-stats -> llama /models" ai-stats 8443 /models 200
expect "waker not -> llama completions" waker 8443 /v1/chat/completions 403
expect "ai-stats not -> llama completions" ai-stats 8443 /completion 403
expect "unknown CN not -> llama models" other 8443 /v1/models 403
out=$(curl -s --max-time 5 --cacert "$t/c/ca.crt" --cert "$t/c/traefik.crt" --key "$t/c/traefik.key" --resolve "ai-server.lan:8443:$SUB.30" -H 'X-Queue-Client: someone-else' -d '{}' https://ai-server.lan:8443/v1/chat/completions)
[ "$out" = "llama /v1/chat/completions ai-server.lan:8443 cn=traefik" ] && echo "ok   queue gets the certificate CN, not the client's header" || { echo "FAIL client CN header: $out"; fail=1; }
code=$(head -c $((17 * 1024 * 1024)) /dev/zero | curl -s -o /dev/null -w '%{http_code}' --max-time 20 --cacert "$t/c/ca.crt" --cert "$t/c/traefik.crt" --key "$t/c/traefik.key" --resolve "ai-server.lan:8443:$SUB.30" -H 'Content-Type: application/json' --data-binary @- https://ai-server.lan:8443/v1/chat/completions)
[ "$code" = 413 ] && echo "ok   llama API body over 16 MiB refused" || { echo "FAIL 17 MiB body: $code"; fail=1; }
expect "ai-stats -> dcgm" ai-stats 9443 /metrics 200 "dcgm /metrics"
expect "traefik not -> dcgm" traefik 9443 /metrics 403
expect "ai-stats -> Web-VPN status" ai-stats 9444 /status 200 "webvpn /status"
expect "waker not -> Web-VPN status" waker 9444 /status 403
curl -s -o /dev/null --max-time 5 --tls-max 1.2 --cacert "$t/c/ca.crt" --cert "$t/c/traefik.crt" --key "$t/c/traefik.key" --resolve "ai-server.lan:3443:$SUB.30" https://ai-server.lan:3443/ \
  && { echo "FAIL TLS 1.2 accepted"; fail=1; } || echo "ok   TLS 1.2 refused"
docker exec "$net-proxy" id -u | grep -qx 101 && echo "ok   runs as 101" || { echo "FAIL not uid 101"; fail=1; }
docker logs "$net-proxy" 2>/dev/null | grep -q 'cn=waker 403' && echo "ok   refusals logged with CN" || { echo "FAIL refusal log"; fail=1; }

[ $fail = 0 ] && echo "all ok" || { echo FAILED; exit 1; }
