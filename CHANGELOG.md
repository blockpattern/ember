# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.1] - 2026-12-16

### Added
- **Color** setting: orange (default) or white Ember, in the menu and in Setup & Status.
- **Status Text** setting: show a label on activity (default), only on hover, or not at all. Available in the menu and in Setup & Status.
- **Hover card** with what Claude is doing right now and, when relevant, how many sub-agents are running, how many chats are active and how many are waiting for review.
- **Crew of mini Embers**: one per running sub-agent (up to four, then a `+N` badge).
- Sessions and sub-agents are counted from Claude Code hook metadata; `GET /state` reports `agents`, `working` and `review`.
- Two new click reactions: shimmy and peekaboo. Preview menu entries for 2, 4 and 7 agents.

### Changed
- New app icon: just the Ember on a transparent background.
- Click reactions no longer rotate the character (the spin and flip reactions are gone; the others were made rotation-free).
- The old on/off "Show Status Bubble" setting is migrated to Status Text (off becomes Hidden).
- While sub-agents are still running, a finished one keeps the pet in the delegating state instead of dropping back to thinking.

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
