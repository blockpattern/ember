# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2026-12-16

### Added
- Transparent, always-on-top overlay pet (Tauri v2) with native menu and tray icon.
- Claude Code integration through a hook binary, with per-tool states: reading, searching, coding, running, testing, browsing, planning, delegating, tool call, attention, error and ready-for-review.
- Automatic Claude Desktop Chat detection on macOS through the Accessibility API.
- MCP activity detection from Claude Desktop logs, and an optional stdio MCP status bridge.
- Idle activities (bed, phone, coffee, stretch, stargaze) and playful click reactions.
- Setup & Status window: one-click connect with a preview of the changes, permission flow, health and preferences.
- Review/attention/error clear when you return to the app Claude is running in (macOS).
- Size from 40 px to 400 px (presets, slider, Ctrl/Cmd/Option + scroll), Hide Details for screen sharing.
- Headless setup commands: `ember --connect`, `--disconnect`, `--status`.

### Build
- Release pipeline: macOS (Apple Silicon and Intel) `.dmg` and Windows installer built by GitHub Actions on version tags, attached to a draft release with SHA-256 checksums.
- New app icon; bundle identifier is `io.github.blockpattern.ember`.

### Security
- Local server accepts loopback requests only, sends no CORS headers, and rejects non-loopback `Host` headers.
