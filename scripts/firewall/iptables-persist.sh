#!/usr/bin/env bash
# iptables-persist.sh — write /etc/iptables/rules.v4/v6 with ONLY our own chains (DOCKER-USER, HOST-GUARD4, HOST-GUARD6) and their hooks, from the live rules (copy of fastpi's _global/scripts/iptables-persist.sh).
# netfilter-persistent restores them at boot, before Docker starts; Docker builds its own chains and keeps DOCKER-USER on restarts. Never `netfilter-persistent save`.
# Each file is tested with --test and must restore into an empty netns before it replaces the old one.
set -euo pipefail

chain() { # tool chain hook-chain: the hooks into it, its rules
  local tool=$1 c=$2 hook=$3
  $tool -S "$c" >/dev/null 2>&1 || return 0
  $tool -S "$hook" | grep -E -- "-j $c\$" || true
  $tool -S "$c" | grep '^-A '
}

write() { # tool out hook:chain...   (all :chain lines first, then hooks and rules)
  local tool=$1 out=$2; shift 2
  local tmp pair; tmp=$(mktemp)
  { echo "# Written by scripts/firewall/iptables-persist.sh: only our own chains, Docker builds its own."
    echo "*filter"
    for pair in "$@"; do ! $tool -S "${pair#*:}" >/dev/null 2>&1 || echo ":${pair#*:} - [0:0]"; done
    for pair in "$@"; do chain "$tool" "${pair#*:}" "${pair%%:*}"; done
    echo "COMMIT"; } > "$tmp"
  "$tool-restore" --test < "$tmp"
  local ns=persist-test-$$
  ip netns add "$ns"
  if ! ip netns exec "$ns" "$tool-restore" < "$tmp"; then ip netns del "$ns"; rm -f "$tmp"; echo "restore into empty netns failed: $out" >&2; exit 1; fi
  ip netns del "$ns"
  mkdir -p /etc/iptables
  [ -e "$out" ] && cp -a "$out" "$out.bak-$(date +%Y%m%d-%H%M%S)"
  install -m 640 "$tmp" "$out"
  rm -f "$tmp"
  echo "persisted to $out"
}

write iptables /etc/iptables/rules.v4 FORWARD:DOCKER-USER INPUT:HOST-GUARD4
write ip6tables /etc/iptables/rules.v6 INPUT:HOST-GUARD6
