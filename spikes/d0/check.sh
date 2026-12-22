#!/bin/bash
# Verifies the D0 program, and then runs it. RATTLE_HOME is as for the check.sh at the top.
set -euo pipefail
cd "$(dirname "$0")/program"
if [ -f ../../../env.sh ]; then source ../../../env.sh; fi
ln -sfn "${RATTLE_HOME:?is not set: it has to be the folder of Rattle\'s source}" rattle
bazel build //:stele
stele=$(readlink -f bazel-bin/stele)

folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
cd "$folder"
truncate -s 12288 value
letters() { printf "%0$1d" 0 | tr 0 "$2"; }
slot() { [ "$(head -c 1 value | od -An -tu1 | tr -d ' ')" = 0 ] && echo 4096 || echo 8192; }
for letter in a b c d; do
    letters 64 $letter | "$stele"
    [ "$(tail -c +$(($(slot) + 1)) value | head -c 64)" = "$(letters 64 $letter)" ]
done
before=$(sha256sum value)
if letters 63 e | "$stele"; then echo "It took a short value" >&2; exit 1; fi
[ "$before" = "$(sha256sum value)" ]
echo "D0 is verified, and it runs."
