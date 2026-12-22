#!/usr/bin/env bash
# Verifies the tree, but for what its BUILD file lists as unproved, builds the store on it, and tests that on 30,000 random histories with crashes. RATTLE is where Rattle is set up.
set -euo pipefail
cd "$(dirname "$0")"
RATTLE=${RATTLE:-$HOME/.local/opt/rattle}
source "$RATTLE/env.sh"
[ -e rattle ] || ln -s "$RATTLE/src/rattle" rattle
bazel build //tree //store/torture

runs=()
for part in 0 1 2 3 4 5; do
    bazel-bin/store/torture/torture 5000 $((part * 5000 + 1)) &
    runs+=($!)
done
for run in "${runs[@]}"; do wait "$run"; done
echo "The tree is verified, but for what tree/BUILD.bazel lists, and the store passes."
