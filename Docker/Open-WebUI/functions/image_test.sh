#!/usr/bin/env bash
# End-to-end test of the image flow on the live stack (spec docs/specs/image-generation.md items 4, 5, 7) with a throwaway admin: 🎨 Generate makes an image, a blocked prompt is refused, an uploaded photo is edited; then the chats are deleted and the images, the photo and the prompt marker must be gone from the data volume and from the raw encrypted volume. Uses the GPU (~2 min). Run on fastpi: bash image_test.sh (bash image_test.sh prompts: does each preset write an image block for the test prompts)
set -euo pipefail
here="$(dirname "$(readlink -f "$0")")"
run() { ssh ai-server-direct "sudo docker exec -i -w /app/backend -e PYTHONPATH=/app/backend -e GLOBAL_LOG_LEVEL=ERROR open-webui python - $*" < "$here/image_e2e.py" 2>/dev/null; }
if [ "${1:-}" = prompts ]; then
  # preset test prompts: private secrets/image-prompts.toml, else the harmless sample
  f="$here/../secrets/image-prompts.toml"; [ -r "$f" ] || f="$here/image-prompts.example.toml"
  run prompts "$(python3 -c 'import base64,json,sys,tomllib;print(base64.b64encode(json.dumps([[c["name"],c["prompt"]] for c in tomllib.load(open(sys.argv[1],"rb"))["prompt"]]).encode()).decode())' "$f")" | grep '^{'
  exit
fi
cases="$here/../../Llama-Queue/secrets/imageblock-cases.toml"
[ -r "$cases" ] || { echo "FAIL  private hard-block cases missing: $cases"; exit 1; }
blocked=$(python3 -c 'import base64,sys,tomllib;print(base64.b64encode(tomllib.load(open(sys.argv[1],"rb"))["e2e"]["blocked"].encode()).decode())' "$cases")
trap 'run cleanup | tail -1' EXIT
fail=0
res=$(run setup "$blocked" | grep '^{')
python3 - "$res" <<'PY' || fail=1
import json, sys
c = json.loads(sys.argv[1])["chats"]
for name, want in (("generate", (True, False, 1)), ("refused", (False, True, 0)), ("edit", (True, False, 1))):
    got = (c[name]["image_in_answer"], c[name]["refusal_box"], c[name]["linked_files"])
    print(f"{'ok  ' if got == want else 'FAIL'}  {name}: image {got[0]}, refusal box {got[1]}, files linked to the chat {got[2]}, {c[name]['seconds']} s")
    if got != want:
        sys.exit(1)
PY
ids=$(python3 -c "import json,sys;r=json.loads(sys.argv[1]);print(' '.join([f for c in r['chats'].values() for f in c['file_ids']]+[r['upload_id']]))" "$res")
samples=$(ssh ai-server-direct "for id in $ids; do p=\$(sudo ls /srv/webui/data/uploads/ | grep ^\$id); s=\$(sudo stat -c %s /srv/webui/data/uploads/\$p); echo -n \"hex:\$(sudo dd if=/srv/webui/data/uploads/\$p bs=1 skip=\$((s/2)) count=64 status=none | xxd -p | tr -d '\n') \"; done")
run delete "'$res'" >/dev/null
start=$(date +%s)
until [ "$(ssh ai-server-direct "sudo ls /srv/webui/data/uploads | grep -c -E '$(echo $ids | tr ' ' '|')'" || true)" = 0 ]; do
  [ $(( $(date +%s) - start )) -lt 180 ] || { echo "FAIL  image files still there after 180 s"; exit 1; }
  sleep 10
done
echo "ok    image files gone $(( $(date +%s) - start )) s after the delete"
n=$(ssh ai-server-direct "sudo grep -rli imgmark-7f3a9c /srv/webui/data --exclude='*.bak*' | wc -l"); [ "$n" = 0 ] && echo "ok    prompt marker in no file" || { echo "FAIL  prompt marker in $n files"; fail=1; }
ssh ai-server-direct 'sudo systemctl start ai-purge-deleted.service'
while read -r m _ out _ jn _ bak; do
  [ "$out" = 0 ] && echo "ok    raw volume: $m… in files/free space 0, journal $jn, bak $bak" || { echo "FAIL  raw volume: $m… still in $out blocks"; fail=1; }
done < <(ssh ai-server-direct "sudo python3 - imgmark-7f3a9c $samples" < "$here/../purge/raw_scan.py")
[ $fail = 0 ] && echo "all ok" || { echo FAILED; exit 1; }
