#!/usr/bin/env bash
# Parity test: the shared scripts are byte-identical copies of fastpi's (spec same-setup-as-fastpi, decision 2A). A difference fails: change fastpi's file first, then copy it here.
# Run on fastpi: bash Docker/_global/tests/test_parity.sh   Env: FASTPI_SCRIPTS (default ~/Projects/Docker/_global/scripts)
set -uo pipefail
here=$(cd "$(dirname "$0")/../scripts" && pwd)
theirs=${FASTPI_SCRIPTS:-$HOME/Projects/Docker/_global/scripts}
SHARED="policy_check.py update-project.sh post-update-check.sh auto_update.py test_policy_check.py test_update_project.sh"
[[ -d $theirs ]] || { echo "FAIL no fastpi scripts at $theirs"; exit 1; }
fails=0
for f in $SHARED; do
  if cmp -s "$theirs/$f" "$here/$f"; then echo "ok   $f"; else echo "FAIL $f differs from $theirs/$f (cp $theirs/$f $here/)"; fails=$((fails + 1)); fi
done
echo "parity: $fails of $(wc -w <<<"$SHARED") differ"
(( fails == 0 ))
