#!/usr/bin/env bash
# Build Ember from source and connect it to Claude Code (macOS / Linux).
#   scripts/install.sh               build + connect
#   scripts/install.sh --uninstall   disconnect
# Most people should use the Setup window instead; this is for headless setups.
set -euo pipefail
cd "$(dirname "$0")/../src-tauri"

if [[ "${1:-}" == "--uninstall" ]]; then
  cargo run --release -q --bin ember -- --disconnect
  exit 0
fi

cargo build --release --bins
BIN="$(pwd)/target/release"
"$BIN/ember" --connect
echo
echo "Done. Start Ember with: $BIN/ember"
