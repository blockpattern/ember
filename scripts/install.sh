#!/usr/bin/env bash
# Build release binaries and wire them into Claude Code + Claude Desktop (macOS/Linux).
#   scripts/install.sh            install
#   scripts/install.sh --uninstall
set -euo pipefail
cd "$(dirname "$0")/../src-tauri"

if [[ "${1:-}" == "--uninstall" ]]; then
  cargo run --release -q --bin ember-hook -- --uninstall
  cargo run --release -q --bin ember-mcp  -- --uninstall
  exit 0
fi

cargo build --release --bins
BIN="$(pwd)/target/release"
"$BIN/ember-hook" --install
"$BIN/ember-mcp" --install
echo
echo "Done. Start the widget with: $BIN/ember"
