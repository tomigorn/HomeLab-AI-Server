#!/usr/bin/env bash
# docker-user-guard.sh — allow-list for container traffic on ai-server (same pattern as fastpi's docker-user-lan-guard.sh).
#
# Published ports bypass INPUT (Docker DNATs them in PREROUTING), so ingress is filtered in DOCKER-USER by the original port:
#   :3000 Open WebUI only from fastpi (Traefik: Authentik, wake gate), :8080 llama API from the LAN (VPN clients arrive NATed from fastpi), :9400 dcgm and :9401 Web-VPN status only from fastpi (ai-stats).
# Egress from the containers to the LAN or internet: Open WebUI only to Traefik 192.168.1.2:443 (OIDC back-channel, extra_hosts), web-vpn gluetun only WireGuard udp/51820 (its own kill switch covers the rest); llama-server, dcgm, the proxies and everything else: nothing.
# Traffic between containers on one bridge never reaches FORWARD here (br_netfilter is not loaded) and Docker's internal networks (bench, replay) are dropped by Docker itself; only eno+ is matched.
# Drops are logged rate-limited (journal: `ai-fw-drop-in:` / `ai-fw-drop-out:`).
# IPv6: no Docker network has IPv6, but docker-proxy also listens on [::] for published ports (link-local reaches them, bypassing the rules above): HOST-GUARD6 drops those ports on eno+.
#
# Idempotent: rebuilds DOCKER-USER and HOST-GUARD6 on every run.
# Persist: `docker-user-guard.sh --persist` (calls iptables-persist.sh: /etc/iptables/rules.v4/v6 get only our own chains). Never `netfilter-persistent save` or `reload`: save freezes Docker's per-bridge rules, reload flushes Docker's live rules.
set -euo pipefail

IFACE=eno+
LAN=192.168.1.0/24
FASTPI=192.168.1.2/32      # Traefik, ai-stats, AdGuard
WEBUI=172.30.10.11/32      # open-webui
GLUETUN=172.30.10.20/32    # web-vpn-gluetun (Proton WireGuard)
WG_PORT=51820
LOG="-m limit --limit 6/min --limit-burst 10 -j LOG --log-prefix"

v4() {
  iptables -N DOCKER-USER 2>/dev/null || true
  iptables -C FORWARD -j DOCKER-USER 2>/dev/null || iptables -I FORWARD -j DOCKER-USER
  iptables -F DOCKER-USER
  iptables -A DOCKER-USER -m conntrack --ctstate ESTABLISHED,RELATED -j RETURN
  dnat() { iptables -A DOCKER-USER -i "$IFACE" -s "$1" -p tcp -m conntrack --ctstate DNAT --ctorigdstport "$2" -j RETURN; }
  dnat "$FASTPI" 3000
  dnat "$LAN" 8080
  dnat "$FASTPI" 9400
  dnat "$FASTPI" 9401
  iptables -A DOCKER-USER -i "$IFACE" $LOG "ai-fw-drop-in: "
  iptables -A DOCKER-USER -i "$IFACE" -j DROP
  iptables -A DOCKER-USER -o "$IFACE" -s "$WEBUI" -d "$FASTPI" -p tcp --dport 443 -j RETURN
  iptables -A DOCKER-USER -o "$IFACE" -s "$GLUETUN" -p udp --dport "$WG_PORT" -j RETURN
  iptables -A DOCKER-USER -o "$IFACE" $LOG "ai-fw-drop-out: "
  iptables -A DOCKER-USER -o "$IFACE" -j DROP
  iptables -A DOCKER-USER -j RETURN
}

v6() {
  ip6tables -N HOST-GUARD6 2>/dev/null || true
  ip6tables -C INPUT -j HOST-GUARD6 2>/dev/null || ip6tables -I INPUT -j HOST-GUARD6
  ip6tables -F HOST-GUARD6
  ip6tables -A HOST-GUARD6 -i "$IFACE" -p tcp -m multiport --dports 3000,8080,9400,9401 -j DROP
  ip6tables -A HOST-GUARD6 -j RETURN
}

v4
v6
echo "DOCKER-USER:"; iptables -L DOCKER-USER -n -v --line-numbers
echo "HOST-GUARD6:"; ip6tables -L HOST-GUARD6 -n -v --line-numbers

if [ "${1:-}" = --persist ]; then
  bash "$(dirname "$(readlink -f "$0")")/iptables-persist.sh"
fi
