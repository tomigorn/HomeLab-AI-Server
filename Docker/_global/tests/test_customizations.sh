#!/usr/bin/env bash
# Registry vs checks: every check id in Docker/_global/post-update.d is named in Docker/CUSTOMIZATIONS.md (Verify column) and every id there has a check; every project with a check has a section.
# Run on fastpi: bash Docker/_global/tests/test_customizations.sh
set -uo pipefail
D=$(cd "$(dirname "$0")/../.." && pwd); REG=$D/CUSTOMIZATIONS.md; PD=$D/_global/post-update.d
[[ -f $REG ]] || { echo "FAIL no $REG"; exit 1; }
ids_checks=$( { grep -ohE '\bcheck "?[a-z0-9-]+\.[a-z0-9.-]+' "$PD"/*.sh | sed 's/^check "\{0,1\}//'; grep -hE '^ *(ok\[|ok = \{|print\(|ok\()' "$PD"/*.sh | grep -oE '"[a-z0-9-]+\.[a-z0-9.-]+"' | tr -d '"'; } | sort -u)
ids_reg=$(grep -oE '`[a-z0-9-]+\.[a-z0-9.-]+`' "$REG" | tr -d '`' | grep -vE '\.(sh|py|md|yaml|toml|css|js|conf|ini|csv|crt|key|service|timer)$' | sort -u)
fails=0
for i in $(comm -23 <(echo "$ids_checks") <(echo "$ids_reg")); do echo "FAIL check $i not in CUSTOMIZATIONS.md"; fails=$((fails + 1)); done
for i in $(comm -13 <(echo "$ids_checks") <(echo "$ids_reg")); do echo "FAIL CUSTOMIZATIONS.md names $i, no check"; fails=$((fails + 1)); done
for f in "$PD"/*.sh; do p=$(basename "$f" .sh); grep -qx "## $p" "$REG" || { echo "FAIL no section ## $p"; fails=$((fails + 1)); }; done
echo "customizations: $(wc -w <<<"$ids_checks") check ids, $fails gaps"
(( fails == 0 ))
