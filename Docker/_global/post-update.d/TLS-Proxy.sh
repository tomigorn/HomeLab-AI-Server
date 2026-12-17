# TLS-Proxy customizations (Docker/CUSTOMIZATIONS.md "TLS-Proxy"). Ports come from .env and are not printed.
if want tls-proxy; then
  TP=$(dirname "${BASH_SOURCE[0]}")/../../TLS-Proxy
  check tls-proxy.nginx-conf '^same$' "$(docker exec tls-proxy cat /etc/nginx/nginx.conf | cmp -s - "$TP/nginx.conf" && echo same || echo 'served nginx.conf differs from the repo')"
  check tls-proxy.client-cert-required '^(400 )+400$' "$(for p in $(sed -n 's/^[A-Z]*_TLS_PORT=//p' "$TP/.env" | sed 's/.*://'); do curl -sk -o /dev/null -w '%{http_code} ' -m 5 "https://127.0.0.1:$p/"; done | xargs)"
  check tls-proxy.image-pin '^same ' "$(pinned_image tls-proxy)"
fi
