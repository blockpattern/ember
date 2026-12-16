# Claude Pet

A transparent, always-on-top desktop companion (macOS + Windows, Tauri v2) that reacts live to **Claude Code** and **Claude Chat** (Claude Desktop app).

```
Claude Code hooks ──► claude-pet-hook ─┐
Claude Desktop logs ─► (notify watcher)├─► POST 127.0.0.1:47821/state ─► Tauri app ─► SVG pet
Claude Desktop MCP ──► claude-pet-mcp ─┤
Claude Code in VS Code/JetBrains/Desktop Code tab uses the same hooks
```

| Path | What |
|---|---|
| `src-tauri/src/main.rs, state.rs, ui.rs` | Overlay window, native menu + tray, state machine, persistence |
| `src-tauri/src/server.rs` | `POST /state`, `GET /health`, CORS (+ Private Network Access header) |
| `src-tauri/src/watcher.rs` | Claude Desktop log watcher (`notify`) |
| `src-tauri/src/bin/hook.rs` | `claude-pet-hook` (Claude Code hook + `--install`) |
| `src-tauri/src/bin/mcp.rs` | `claude-pet-mcp` (stdio MCP bridge + `--install`) |
| `src/` | Animated SVG frontend (plain HTML/CSS/JS, no bundler) |
| `scripts/install.sh`, `install.ps1` | Build + wire everything up |

## Requirements

Rust ≥ 1.77 (tested 1.100). macOS needs Xcode command line tools; Windows needs WebView2 (preinstalled on Win 11) and the MSVC build tools.

## Build and run

```bash
cd src-tauri
cargo build --release --bins        # builds claude-pet, claude-pet-hook, claude-pet-mcp
./target/release/claude-pet         # the widget (macOS: lives in the menu bar, no Dock icon)
```

Windows: `.\target\release\claude-pet.exe`. For a packaged installer run `npm i && npm run icons && npm run build` (the bundled `icons/` are placeholders; `npm run icons` regenerates the full set from `icons/icon.png`).

## Wire it up

One command does steps 1 and 2 (it builds, then registers both binaries). Claude Code hooks apply to every client that reads `~/.claude/settings.json`: the terminal CLI, the VS Code / JetBrains extensions and the Claude Desktop Code tab:

```bash
scripts/install.sh                  # macOS / Linux
```
```powershell
powershell -ExecutionPolicy Bypass -File scripts\install.ps1   # Windows
```

### 1. Claude Code, `~/.claude/settings.json`

```bash
./src-tauri/target/release/claude-pet-hook --install      # --uninstall to remove
```

This adds the hook to `UserPromptSubmit`, `PreToolUse` (matcher `*`), `PermissionRequest` (matcher `*`), `Notification`, `Stop` and `SessionEnd`, replaces any earlier claude-pet entries, keeps your other hooks, and saves a `settings.json.bak`. Manual equivalent for each event:

```json
{ "hooks": { "PreToolUse": [ { "matcher": "*", "hooks": [ { "type": "command", "command": "\"/abs/path/claude-pet-hook\"" } ] } ] } }
```

Restart running Claude Code sessions (or open `/hooks`) so they pick it up. Test without Claude: `claude-pet-hook --send coding "hello"`.

| Event / tool | State |
|---|---|
| `UserPromptSubmit`, `PostToolUse` | thinking |
| `Read`, `LS` | reading |
| `Grep`, `Glob` | searching |
| `Edit`, `Write` | coding |
| `Bash` (test runners) | testing |
| `Bash` (anything else) | running |
| `WebSearch`, `WebFetch` | browsing |
| `Task` / `Agent` | delegating |
| `TodoWrite`, plan mode | planning |
| any other tool / MCP tool | toolcall |
| `PermissionRequest`, `Notification`, `AskUserQuestion` | attention |
| `PostToolUseFailure`, `StopFailure` | error |
| `Stop` | **review** (reply finished, go look; holds until your next prompt) |
| `SessionEnd` | idle (random activity: bed, phone, coffee, stretch, stargaze) |

### 2. Claude Desktop MCP bridge, `claude_desktop_config.json`

```bash
./src-tauri/target/release/claude-pet-mcp --install       # --uninstall to remove
```

Adds this under `mcpServers` (file: `~/Library/Application Support/Claude/claude_desktop_config.json` on macOS, `%APPDATA%\Claude\claude_desktop_config.json` on Windows; a `.bak` is kept):

```json
{ "mcpServers": { "claude-pet": { "command": "/abs/path/claude-pet-mcp", "args": [] } } }
```

Fully quit and reopen Claude Desktop. The server exposes `set_pet_status(state, detail?)` and `pet_ping()`; any call pings the pet as *Chat*. To make Claude use it on its own, add to your preferences or a Project's instructions: *"At the start of each reply call `set_pet_status` with state `thinking`, and call it with `idle` when finished."*

### 3. Claude Desktop Chat (automatic)

Two automatic sources, no setup beyond one permission:

- **Accessibility watcher (macOS):** the pet reads Claude Desktop's window for the "Stop" button and tool-status text to know when Chat is generating and what it's doing, and shows `review` when the reply finishes. On first launch macOS asks for **Accessibility** access: allow `claude-pet` in System Settings > Privacy & Security > Accessibility (it starts working without a restart). It never reads or stores message text. Debug: run with `CLAUDE_PET_AX_DEBUG=1`.
- **Log watcher:** MCP tool calls in `~/Library/Logs/Claude` (macOS) or `%APPDATA%\Claude\logs` / `%LOCALAPPDATA%\Claude\Logs` (Windows) map to states. Windows has no Accessibility watcher yet.
- The MCP bridge (`claude-pet-mcp`) stays available if you want Claude to report state explicitly; it is optional.

## Using the widget

Right-click the pet (or use the menu-bar/tray icon) for: status header, Pause Animations, Always on Top, Lock Position, Click-Through Mode, Show Status Bubble, Snap to Corner, Size (Tiny 40px to Huge 320px, or **Custom (slider)** from 40 to 400px; also Ctrl/Cmd/Option + scroll over the pet), Preview State, Launch at Login, Hide/Show, Quit. Settings and position persist. With **Click-Through** on you can't right-click the pet, so use the tray icon to turn it off.

States fall back to idle after silence (60 s for tools, 3 min for thinking, 15 min for review, 10 min for attention).

## Local API

```bash
curl -X POST 127.0.0.1:47821/state -H 'content-type: application/json' \
  -d '{"source":"chat","state":"browsing","detail":"searching the web"}'
```

`source`: `code` | `chat`. `state`: `idle thinking reading searching coding running testing browsing planning delegating toolcall attention review error`. Bad state returns 400.

## Preview the frontend in a browser

Serve `src/` (`python3 -m http.server -d src`) and open `/index.html` to cycle every state, or pin one: `?state=review&size=240&corner=tl` or `?state=idle&variant=bed`, add `&paused` to see the paused look.
