# Build Ember from source and connect it to Claude Code (Windows).
#   powershell -ExecutionPolicy Bypass -File scripts\install.ps1
#   powershell -ExecutionPolicy Bypass -File scripts\install.ps1 -Uninstall
# Most people should use the Setup window instead; this is for headless setups.
param([switch]$Uninstall)
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..\src-tauri")

if ($Uninstall) {
  cargo run --release -q --bin ember -- --disconnect
  exit 0
}

cargo build --release --bins
$bin = Join-Path (Get-Location) "target\release"
& "$bin\ember.exe" --connect
Write-Host ""
Write-Host "Done. Start Ember with: $bin\ember.exe"
