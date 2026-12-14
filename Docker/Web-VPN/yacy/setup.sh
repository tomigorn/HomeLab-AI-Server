#!/usr/bin/env bash
# YaCy data on the encrypted WD: creates /srv/bulk/yacy, writes settings.conf and the admin password hash into yacy.conf. Run with YaCy stopped (it rewrites yacy.conf while running).
# ai-server: sudo bash ~/HomeLab-AI-Server/Docker/Web-VPN/yacy/setup.sh
set -euo pipefail
here="$(dirname "$(readlink -f "$0")")"
bulk="${BULK_MOUNT:-/srv/bulk}"
data="${YACY_DATA:-$bulk/yacy}"
secret="${YACY_SECRET:-$here/../secrets/yacy.env}"
container="${YACY_CONTAINER-web-vpn-yacy}"
owner="${YACY_OWNER-100:101}"

mountpoint -q "$bulk" || { echo "$bulk is not mounted (WD locked?): nothing written" >&2; exit 1; }
[[ "$data" == "$bulk"/* ]] || { echo "$data is not on $bulk" >&2; exit 1; }
if [ -n "$container" ] && [ "$(docker inspect -f '{{.State.Running}}' "$container" 2>/dev/null)" = true ]; then
    echo "$container is running: stop it first (docker stop $container)" >&2; exit 1
fi
pw=$(sed -n 's/^YACY_ADMIN_PASSWORD=//p' "$secret" | head -n 1)
[ ${#pw} -ge 20 ] || { echo "$secret: YACY_ADMIN_PASSWORD missing or shorter than 20 characters" >&2; exit 1; }

install -d -m 700 "$data" "$data/SETTINGS"
conf="$data/SETTINGS/yacy.conf"
[ -e "$conf" ] || install -m 600 /dev/null "$conf"

set_key() {
    KEY="$1" VALUE="$2" awk 'BEGIN { k = ENVIRON["KEY"]; v = ENVIRON["VALUE"] }
        { split($0, kv, "="); name = kv[1]; gsub(/[ \t]+$/, "", name) }
        name == k { if (!done) print k "=" v; done = 1; next }
        { print }
        END { if (!done) print k "=" v }' "$conf" > "$conf.new"
    cat "$conf.new" > "$conf" && rm "$conf.new"
}

while IFS= read -r line; do
    [[ -z "$line" || "$line" == \#* ]] && continue
    set_key "${line%%=*}" "${line#*=}"
done < "$here/settings.conf"

realm=$(sed -n 's/^adminRealm=//p' "$here/settings.conf")
set_key adminAccountBase64MD5 "MD5:$(printf '%s' "admin:$realm:$pw" | md5sum | cut -d' ' -f1)"
grep -q '^network.unit.agent=p-' "$conf" || set_key network.unit.agent "p-$(od -An -N4 -tx1 /dev/urandom | tr -d ' \n')"

chmod 600 "$conf"
[ -z "$owner" ] || chown "$owner" "$data" "$data/SETTINGS" "$conf"
echo "yacy.conf: $(grep -c . "$conf") settings, admin hash set, peer $(sed -n 's/^network.unit.agent=//p' "$conf")"
