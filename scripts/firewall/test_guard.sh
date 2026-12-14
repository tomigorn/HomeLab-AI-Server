#!/usr/bin/env bash
# Runs docker-user-guard.sh in a throwaway network namespace and checks the rules it builds. Needs root (sudo). Run: sudo bash scripts/firewall/test_guard.sh
set -uo pipefail
here="$(dirname "$(readlink -f "$0")")"
ns=fw-test-$$
ip netns add "$ns"
trap 'ip netns del "$ns"' EXIT
fail=0
check() { if grep -qxF -- "$2" <<<"$rules"; then echo "ok   $1"; else echo "FAIL $1: missing '$2'"; fail=1; fi; }
absent() { if grep -qF -- "$2" <<<"$rules"; then echo "FAIL $1: found '$2'"; fail=1; else echo "ok   $1"; fi; }

ip netns exec "$ns" bash "$here/docker-user-guard.sh" >/dev/null || { echo "FAIL guard script exited non-zero"; exit 1; }
ip netns exec "$ns" bash "$here/docker-user-guard.sh" >/dev/null
rules=$(ip netns exec "$ns" iptables -S; ip netns exec "$ns" ip6tables -S | sed 's/^/v6 /')

check "hook into FORWARD" "-A FORWARD -j DOCKER-USER"
[ "$(ip netns exec "$ns" iptables -S DOCKER-USER | sed -n 2p)" = "-A DOCKER-USER -m conntrack --ctstate RELATED,ESTABLISHED -j RETURN" ] && echo "ok   established is rule 1" || { echo "FAIL established is not rule 1"; fail=1; }
check ":3000 only from fastpi" "-A DOCKER-USER -s 192.168.1.2/32 -i eno+ -p tcp -m conntrack --ctstate DNAT --ctorigdstport 3000 -j RETURN"
check ":8080 from the LAN" "-A DOCKER-USER -s 192.168.1.0/24 -i eno+ -p tcp -m conntrack --ctstate DNAT --ctorigdstport 8080 -j RETURN"
check ":9400 only from fastpi" "-A DOCKER-USER -s 192.168.1.2/32 -i eno+ -p tcp -m conntrack --ctstate DNAT --ctorigdstport 9400 -j RETURN"
check ":9401 only from fastpi" "-A DOCKER-USER -s 192.168.1.2/32 -i eno+ -p tcp -m conntrack --ctstate DNAT --ctorigdstport 9401 -j RETURN"
check "other ingress dropped" "-A DOCKER-USER -i eno+ -j DROP"
check "Open WebUI → SSO via Traefik" "-A DOCKER-USER -s 172.30.10.11/32 -d 192.168.1.2/32 -o eno+ -p tcp -m tcp --dport 443 -j RETURN"
check "gluetun → WireGuard only" "-A DOCKER-USER -s 172.30.10.20/32 -o eno+ -p udp -m udp --dport 51820 -j RETURN"
check "other egress dropped" "-A DOCKER-USER -o eno+ -j DROP"
check "drops logged, rate-limited (in)" "-A DOCKER-USER -i eno+ -m limit --limit 6/min --limit-burst 10 -j LOG --log-prefix \"ai-fw-drop-in: \""
check "drops logged, rate-limited (out)" "-A DOCKER-USER -o eno+ -m limit --limit 6/min --limit-burst 10 -j LOG --log-prefix \"ai-fw-drop-out: \""
absent "llama-server has no egress" "-s 172.30.10.10"
absent "dcgm has no egress" "-s 172.30.10.12"
check "IPv6 hook" "v6 -A INPUT -j HOST-GUARD6"
check "IPv6 published ports dropped" "v6 -A HOST-GUARD6 -i eno+ -p tcp -m multiport --dports 3000,8080,9400,9401 -j DROP"
n=$(grep -c -- "-A FORWARD -j DOCKER-USER" <<<"$rules"); [ "$n" = 1 ] && echo "ok   idempotent (one hook after two runs)" || { echo "FAIL $n FORWARD hooks"; fail=1; }
n=$(grep -c -- "-A INPUT -j HOST-GUARD6" <<<"$rules"); [ "$n" = 1 ] && echo "ok   idempotent (one v6 hook)" || { echo "FAIL $n v6 hooks"; fail=1; }

[ $fail = 0 ] && echo "all ok" || { echo FAILED; exit 1; }
