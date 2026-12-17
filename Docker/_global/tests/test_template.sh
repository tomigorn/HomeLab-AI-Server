#!/usr/bin/env bash
# Template test: every project under Docker/ has the fastpi template (sectioned compose, .env + .env.example with the same keys, secret values only as <placeholder>, own .gitignore that ignores .env, COMPOSE_PROJECT_NAME = folder lowercase).
# Run on fastpi: bash Docker/_global/tests/test_template.sh   Exit 0 all pass, 1 a gap (one FAIL line each).
set -uo pipefail
D=$(cd "$(dirname "$0")/../.." && pwd)
fails=0 n=0
fail() { echo "FAIL $1: $2"; fails=$((fails + 1)); }
keys() { grep -E '^[A-Za-z_][A-Za-z0-9_]*=' "$1" | cut -d= -f1; }
for dir in "$D"/*/; do
  p=$(basename "$dir"); [[ $p == _* ]] && continue
  c=$dir/docker-compose.yaml; [[ -f $c ]] || continue
  n=$((n + 1))
  grep -q '^# Services =' "$c" || fail "$p" "docker-compose.yaml has no '# Services' banner"
  for f in .env .env.example .gitignore; do [[ -f $dir/$f ]] || fail "$p" "$f missing"; done
  [[ -f $dir/.env && -f $dir/.env.example ]] || continue
  git -C "$D" check-ignore -q "$dir/.env" || fail "$p" ".env not gitignored"
  git -C "$D" check-ignore -q "$dir/.env.example" && fail "$p" ".env.example is gitignored"
  [[ -f $dir/.gitignore ]] && ! grep -qx '.env' "$dir/.gitignore" && fail "$p" "own .gitignore lacks .env"
  [[ $(keys "$dir/.env") == "$(keys "$dir/.env.example")" ]] || fail "$p" ".env and .env.example keys differ"
  while IFS='=' read -r k v; do
    e=$(grep -m1 "^$k=" "$dir/.env.example" | cut -d= -f2-)
    [[ $e == "$v" || $e =~ \<[^\>]+\> ]] || fail "$p" "$k differs in .env.example and is no <placeholder>"
    [[ $k =~ PASSWORD|SECRET|TOKEN|KEY && ! $k =~ _(FILE|PATH|DIR)$ && -n $v && ! $e =~ ^\<.+\>$ ]] && fail "$p" "$k looks secret: .env.example needs a <placeholder>"
  done < <(grep -E '^[A-Za-z_][A-Za-z0-9_]*=' "$dir/.env")
  [[ $(grep -m1 '^COMPOSE_PROJECT_NAME=' "$dir/.env" | cut -d= -f2) == "${p,,}" ]] || fail "$p" "COMPOSE_PROJECT_NAME is not ${p,,}"
done
echo "template: $n projects, $fails gaps"
(( fails == 0 ))
