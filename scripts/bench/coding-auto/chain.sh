#!/usr/bin/env bash
# The whole comparison on ai-server: chain.sh <results dir> <pid to wait for or 0>. Qwen4 alone, one and two loops over it, then with the planner.
set -uo pipefail
here="$(dirname "$(readlink -f "$0")")"; r=$1
[ "$2" = 0 ] || tail --pid="$2" -f /dev/null
bash "$here/samples.sh" "$r/r1" normal
LOOP="$r/r1" bash "$here/samples.sh" "$r/loop1" normal
LOOP="$r/loop1" bash "$here/samples.sh" "$r/loop2" normal
bash "$here/samples.sh" "$r/r1" hard
echo "chain done"
