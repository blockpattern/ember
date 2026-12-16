#!/usr/bin/env bash
# Set the app version everywhere it lives, then print the release steps.
#   scripts/bump-version.sh 0.2.0
set -euo pipefail
cd "$(dirname "$0")/.."

V="${1:-}"
if [[ ! "$V" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "usage: $0 MAJOR.MINOR.PATCH (for example 0.2.0)" >&2
  exit 1
fi

perl -0pi -e 's/^version = "[^"]*"/version = "'"$V"'"/m' src-tauri/Cargo.toml
perl -0pi -e 's/^(  "version": ")[^"]*"/${1}'"$V"'"/m' src-tauri/tauri.conf.json package.json
(cd src-tauri && cargo update -p ember --offline >/dev/null 2>&1 || cargo check -q --bins)

cat <<MSG
Version set to $V in Cargo.toml, tauri.conf.json, package.json and Cargo.lock.

Next:
  1. Move the "Unreleased" notes in CHANGELOG.md under a new "## [$V]" heading.
  2. git commit -am "chore: release v$V"
  3. git tag v$V && git push origin main v$V
  4. Wait for the Release workflow, check the draft release on GitHub, then publish it.
MSG
