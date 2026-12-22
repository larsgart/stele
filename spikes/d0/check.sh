#!/bin/bash
# Checks the D0 model from scratch, with no cache. RATTLE names the folder that holds Rattle's source and toolchain.
set -euo pipefail
cd "$(dirname "$0")/model"
rattle=${RATTLE:-$HOME/.local/opt/rattle}/src
cat > antt-project.json <<END
{"name": "stele", "mounts": {"std": "$rattle/antt/lib", "native": "$rattle/antt/lib/native"}, "native-extensions": ["nat"]}
END
"$rattle/rattle/build/cargo/release/antt" check --no-cache src
