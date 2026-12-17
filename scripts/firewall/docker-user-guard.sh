#!/usr/bin/env bash
# docker-user-guard.sh — allow-list for container traffic on ai-server (same pattern as fastpi's docker-user-lan-guard.sh).
#
# Published ports bypass INPUT (Docker DNATs them in PREROUTING), so ingress is filtered in DOCKER-USER by the original port:
#   only the TLS proxy (Docker/TLS-Proxy, client certificates) and only from fastpi: :3443 Open WebUI, :8443 llama API (LAN/VPN clients use https://ai-api.holy-grail.ch on fastpi), :9443 dcgm, :9444 Web-VPN status.
#   The plaintext ports (:3000 Open WebUI, :8080 llama, :9400 dcgm, :9401 Web-VPN) are not reachable from the LAN; 127.0.0.1 and the docker networks keep using them.
# Egress from the containers to the LAN or internet: Open WebUI only to Traefik 192.168.1.2:443 (OIDC back-channel, extra_hosts), web-vpn gluetun only WireGuard udp/51820 (its own kill switch covers the rest); llama-server, dcgm, the proxies and everything else: nothing.
# Traffic between containers on one bridge never reaches FORWARD here (br_netfilter is not loaded) and Docker's internal networks (bench, replay) are dropped by Docker itself; only eno+ is matched.
# Host services (INPUT, chain HOST-GUARD4): containers on the docker bridges (br-+, docker0) reach nothing on the host: sshd :22 and the docker-proxy ports are dropped; only replies to host-initiated connections (ai-idle, ai-status polls, docker-proxy) pass. LAN ssh arrives on eno+ and is not touched.
# Drops are logged rate-limited (journal: `ai-fw-drop-in:` / `ai-fw-drop-out:`).
# IPv6: no Docker network has IPv6, but docker-proxy also listens on [::] for published ports (link-local reaches them, bypassing the rules above): HOST-GUARD6 drops those ports on eno+.
#
# Idempotent: rebuilds DOCKER-USER, HOST-GUARD4 and HOST-GUARD6 on every run.
# Rollback of the INPUT guard alone: iptables -D INPUT -j HOST-GUARD4 && iptables -F HOST-GUARD4 && iptables -X HOST-GUARD4; then restore the newest /etc/iptables/rules.v4.bak-* (or rerun iptables-persist.sh).
# Persist: `docker-user-guard.sh --persist` (calls iptables-persist.sh: /etc/iptables/rules.v4/v6 get only our own chains). Never `netfilter-persistent save` or `reload`: save freezes Docker's per-bridge rules, reload flushes Docker's live rules.
set -euo pipefail

IFACE=eno+
FASTPI=192.168.1.2/32      # Traefik, waker, ai-stats
TLS_PORTS="3443 8443 9443 9444"
PUBLISHED6=3000,8080,9400,9401,3443,8443,9443,9444
WEBUI=172.30.10.11/32      # open-webui
GLUETUN=172.30.10.20/32    # web-vpn-gluetun (WireGuard to the VPN provider)
WG_PORT=51820
LOG="-m limit --limit 6/min --limit-burst 10 -j LOG --log-prefix"

v4() {
  iptables -N DOCKER-USER 2>/dev/null || true
  iptables -C FORWARD -j DOCKER-USER 2>/dev/null || iptables -I FORWARD -j DOCKER-USER
  iptables -F DOCKER-USER
  iptables -A DOCKER-USER -m conntrack --ctstate ESTABLISHED,RELATED -j RETURN
  dnat() { iptables -A DOCKER-USER -i "$IFACE" -s "$1" -p tcp -m conntrack --ctstate DNAT --ctorigdstport "$2" -j RETURN; }
  for p in $TLS_PORTS; do dnat "$FASTPI" "$p"; done
  iptables -A DOCKER-USER -i "$IFACE" $LOG "ai-fw-drop-in: "
  iptables -A DOCKER-USER -i "$IFACE" -j DROP
  iptables -A DOCKER-USER -o "$IFACE" -s "$WEBUI" -d "$FASTPI" -p tcp --dport 443 -j RETURN
  iptables -A DOCKER-USER -o "$IFACE" -s "$GLUETUN" -p udp --dport "$WG_PORT" -j RETURN
  iptables -A DOCKER-USER -o "$IFACE" $LOG "ai-fw-drop-out: "
  iptables -A DOCKER-USER -o "$IFACE" -j DROP
  iptables -A DOCKER-USER -j RETURN
}

host4() {
  iptables -N HOST-GUARD4 2>/dev/null || true
  iptables -C INPUT -j HOST-GUARD4 2>/dev/null || iptables -I INPUT -j HOST-GUARD4
  iptables -F HOST-GUARD4
  iptables -A HOST-GUARD4 -i br-+ -m conntrack --ctstate ESTABLISHED,RELATED -j RETURN
  iptables -A HOST-GUARD4 -i br-+ $LOG "ai-fw-drop-host: "
  iptables -A HOST-GUARD4 -i br-+ -j DROP
  iptables -A HOST-GUARD4 -i docker0 -j DROP
  iptables -A HOST-GUARD4 -j RETURN
}

v6() {
  ip6tables -N HOST-GUARD6 2>/dev/null || true
  ip6tables -C INPUT -j HOST-GUARD6 2>/dev/null || ip6tables -I INPUT -j HOST-GUARD6
  ip6tables -F HOST-GUARD6
  ip6tables -A HOST-GUARD6 -i "$IFACE" -p tcp -m multiport --dports "$PUBLISHED6" -j DROP
  ip6tables -A HOST-GUARD6 -j RETURN
}

v4
host4
v6
echo "DOCKER-USER:"; iptables -L DOCKER-USER -n -v --line-numbers
echo "HOST-GUARD4:"; iptables -L HOST-GUARD4 -n -v --line-numbers
echo "HOST-GUARD6:"; ip6tables -L HOST-GUARD6 -n -v --line-numbers

if [ "${1:-}" = --persist ]; then
  bash "$(dirname "$(readlink -f "$0")")/iptables-persist.sh"
fi
