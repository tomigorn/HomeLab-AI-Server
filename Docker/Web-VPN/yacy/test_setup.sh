#!/usr/bin/env bash
# Checks setup.sh against throwaway dirs (no root, no Docker). Run: bash Docker/Web-VPN/yacy/test_setup.sh
set -uo pipefail
here="$(dirname "$(readlink -f "$0")")"
work=$(mktemp -d /tmp/yacy-setup-test.XXXXXX)
trap 'rm -r "$work"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
pw="test-password-0123456789abcdef"
printf 'YACY_ADMIN_PASSWORD=%s\n' "$pw" > "$work/yacy.env"
run() { YACY_SECRET="$work/yacy.env" YACY_CONTAINER="" YACY_OWNER="" bash "$here/setup.sh" "$@" 2>&1; }

mkdir "$work/locked"
out=$(BULK_MOUNT="$work/locked" YACY_DATA="$work/locked/yacy" run); rc=$?
[ $rc -ne 0 ] && ok "refuses while the WD is not mounted" || bad "ran on an unmounted bulk dir"
[ ! -e "$work/locked/yacy" ] && ok "nothing written to the plain disk" || bad "created $work/locked/yacy"

data="$work/yacy"
out=$(BULK_MOUNT=/tmp YACY_DATA="$data" run); rc=$?
[ $rc -eq 0 ] && ok "runs on a mounted bulk" || bad "exit $rc: $out"
conf="$data/SETTINGS/yacy.conf"
grep -qxF "cluster.mode=privatepeer" "$conf" && ok "private Robinson peer" || bad "cluster.mode missing"
grep -qxF "allowDistributeIndex=false" "$conf" && grep -qxF "allowReceiveIndex=false" "$conf" && ok "no index distribution, no index receive" || bad "DHT flags missing"
grep -qxF "network.unit.definition=defaults/yacy.network.private.unit" "$conf" && ok "own network unit (no bootstrap, no update servers)" || bad "network unit missing"
grep -qxF "adminAccountForLocalhost=false" "$conf" && ok "localhost is no admin" || bad "localhost admin not off"
want="MD5:$(printf '%s' "admin:YaCy:$pw" | md5sum | cut -d' ' -f1)"
grep -qxF "adminAccountBase64MD5=$want" "$conf" && ok "admin hash from the secret file" || bad "admin hash wrong"
grep -qF "$pw" <<<"$out" && bad "password printed" || ok "password never printed"
grep -qF "$pw" "$conf" && bad "password stored in clear" || ok "password not stored in clear"
agent=$(grep '^network.unit.agent=' "$conf" | cut -d= -f2)
[[ "$agent" =~ ^p-[0-9a-f]{8}$ ]] && ok "random peer name $agent" || bad "peer name '$agent'"
[ "$(stat -c %a "$conf")" = 600 ] && ok "yacy.conf mode 600" || bad "yacy.conf mode $(stat -c %a "$conf")"

echo "Version=1.942" >> "$conf"
sed -i 's/^cluster.mode=.*/cluster.mode=publicpeer/' "$conf"
BULK_MOUNT=/tmp YACY_DATA="$data" run >/dev/null
[ "$(grep -c '^cluster.mode=' "$conf")" = 1 ] && grep -qxF "cluster.mode=privatepeer" "$conf" && ok "second run resets a changed key, no duplicates" || bad "cluster.mode after rerun: $(grep '^cluster.mode=' "$conf")"
grep -qxF "Version=1.942" "$conf" && ok "keys YaCy wrote itself are kept" || bad "foreign key lost"
[ "$(grep '^network.unit.agent=' "$conf" | cut -d= -f2)" = "$agent" ] && ok "peer name stays" || bad "peer name changed"

printf 'YACY_ADMIN_PASSWORD=short\n' > "$work/yacy.env"
BULK_MOUNT=/tmp YACY_DATA="$data" run >/dev/null && bad "accepted a short password" || ok "refuses a password under 20 characters"

[ $fail = 0 ] && echo "all ok" || { echo FAILED; exit 1; }
