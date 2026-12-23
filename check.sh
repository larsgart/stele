#!/usr/bin/env bash
# Checks all proofs, builds the store, and tests it: 30,000 random histories with crashes, and the command-line tool.
# RATTLE_HOME is the folder of Rattle's source. An `env.sh` here, which git ignores, may set that and more.
set -euo pipefail
cd "$(dirname "$0")"
if [ -f env.sh ]; then source ./env.sh; fi
ln -sfn "${RATTLE_HOME:?is not set: it has to be the folder of Rattle\'s source}" rattle
bazel build //tree //codec //engine //commit //file //examples/rename //records //store/torture //cli:stele

runs=()
for part in 0 1 2 3 4 5; do
    bazel-bin/store/torture/torture 5000 $((part * 5000 + 1)) &
    runs+=($!)
done
cli/test.sh &
runs+=($!)
for run in "${runs[@]}"; do wait "$run"; done
echo "The proofs hold, and the tests pass."
