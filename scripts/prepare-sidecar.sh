#!/usr/bin/env bash
# Build ember-hook for a target and place it where Tauri's `externalBin` expects
# it: src-tauri/binaries/ember-hook-<target-triple>[.exe]
#   scripts/prepare-sidecar.sh [target-triple]   (default: the host triple)
set -euo pipefail
cd "$(dirname "$0")/../src-tauri"

TARGET="${1:-$(rustc -vV | sed -n 's/^host: //p')}"
EXT=""
[[ "$TARGET" == *windows* ]] && EXT=".exe"

cargo build --release --bin ember-hook --target "$TARGET"
mkdir -p binaries
cp "target/$TARGET/release/ember-hook$EXT" "binaries/ember-hook-$TARGET$EXT"
echo "sidecar ready: src-tauri/binaries/ember-hook-$TARGET$EXT"
