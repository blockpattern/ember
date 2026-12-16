# Build release binaries and wire them into Claude Code + Claude Desktop (Windows).
#   powershell -ExecutionPolicy Bypass -File scripts\install.ps1
#   powershell -ExecutionPolicy Bypass -File scripts\install.ps1 -Uninstall
param([switch]$Uninstall)
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..\src-tauri")

if ($Uninstall) {
  cargo run --release -q --bin claude-pet-hook -- --uninstall
  cargo run --release -q --bin claude-pet-mcp -- --uninstall
  exit 0
}

cargo build --release --bins
$bin = Join-Path (Get-Location) "target\release"
& "$bin\claude-pet-hook.exe" --install
& "$bin\claude-pet-mcp.exe" --install
Write-Host ""
Write-Host "Done. Start the widget with: $bin\claude-pet.exe"
