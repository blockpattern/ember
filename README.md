<h1 align="center">Ember</h1>

<p align="center">
  <b>See what Claude is doing, at a glance, without clicking into anything.</b><br />
  A tiny character on your desktop that shows the live status of your <b>Claude Code</b> and <b>Claude</b> work,<br />
  across every window, terminal and editor, and tells you the moment something is ready for you.
</p>

<p align="center">
  <a href="https://github.com/blockpattern/ember/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/blockpattern/ember/actions/workflows/ci.yml/badge.svg" /></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-d97757.svg" /></a>
  <img alt="Platforms" src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows-444.svg" />
  <img alt="Built with Tauri" src="https://img.shields.io/badge/built%20with-Tauri%20v2-24c8db.svg" />
</p>

> Ember is an independent, open-source project. It is not affiliated with, endorsed by, or sponsored by Anthropic. "Claude" is a trademark of Anthropic.

## Why

Claude works while you do something else. You alt-tab to a terminal to see if it is still thinking, whether it is stuck on a permission prompt, or whether it finished ten minutes ago.

Ember sits in the corner of your screen and shows all of that without you touching anything. Keep it small and let the animation tell you what is happening, or hover over it for the details. It works with every Claude Code window, in any terminal or editor, and with the Claude desktop app.

## What you can see at a glance

| What Claude is doing | What Ember shows |
|---|---|
| Thinking | Thought bubble, chin in hand |
| Reading a file | Reads an open book |
| Searching files (grep, glob) | Sweeps a magnifying glass over a stack of files |
| Editing or writing code | Types at a laptop while code characters pop out of the screen |
| Running a command | Works at a terminal |
| Running tests | Ticks off a checklist |
| Searching or fetching the web | Holds a globe |
| Planning (todo lists, plan mode) | Writes a checklist |
| Running sub-agents | Calls them in over a radio, with one mini Ember per agent |
| Any other tool or MCP tool | Plugs in a tool |
| Needs your input or permission | Jumps and waves |
| Something failed | Dizzy, with stars |
| **Finished, ready for you to review** | Points at a report on a laptop with both arms |
| Nothing running | Naps in a bed, scrolls a phone, sips coffee, stretches, stargazes |

The *ready for review* and *needs you* states clear on their own once you come back to the app Claude is running in, so you never have to dismiss anything.

### Parallel work

When Claude runs several sub-agents at once, a **crew of mini Embers** appears along the bottom edge, one per running agent (up to four, then a `+N` badge). They pop in as agents start and pop out as they finish. With several chats going, Ember keeps count of those too.

### Status text: always, on hover, or never

Ember can label what it is doing, or stay completely clean. Choose in the right-click menu under **Status Text** or in Setup & Status:

| Mode | Behaviour |
|---|---|
| **Show on activity** (default) | A short label appears when something happens, then fades. Hover for the details card. |
| **Only on hover** | Nothing is shown until the mouse is over Ember. |
| **Hidden** | No text at all. The animations do the talking. |

The hover card shows what Claude is doing right now (for example `Coding · main.rs`), and, only when relevant, how many agents are running, how many chats are active, and how many finished chats are waiting for review:

```
● Coding · main.rs
  3 agents · 2 chats · 1 to review
```

File names and commands can be hidden from the card too (**Hide Details**), which is handy when sharing your screen.

### Colour

Ember is orange by default. If you would rather have a white one, choose **Color → White** in the right-click menu or in Setup & Status. Props keep their own colours; only the character changes.

Click Ember for a playful reaction.

## Install

Download the latest installer from the [Releases](https://github.com/blockpattern/ember/releases) page:

| Platform | File |
|---|---|
| macOS, Apple Silicon (M1 and later) | `Ember_x.y.z_aarch64.dmg` |
| macOS, Intel | `Ember_x.y.z_x64.dmg` |
| Windows 10/11 | `Ember_x.y.z_x64-setup.exe` |

Verify a download against `SHA256SUMS.txt` on the same page if you like (`shasum -a 256 -c SHA256SUMS.txt`).

**The installers are not code-signed yet**, so your OS will warn you the first time:

- **macOS:** drag Ember to Applications and open it. If macOS blocks it, go to *System Settings → Privacy & Security*, scroll down and click **Open Anyway**. Or run `xattr -dr com.apple.quarantine /Applications/Ember.app` once.
- **Windows:** if SmartScreen appears, click **More info → Run anyway**. Ember installs for your user only and needs no administrator rights.

You can also build from source (see [Development](#development)).

On first launch Ember opens a **Setup & Status** window that connects it to Claude. You can reopen it any time from the menu.

### Claude Code (terminal, VS Code, JetBrains, Claude Desktop Code tab)

Click **Connect** in the Setup window. Ember copies a small hook program to a permanent per-user folder and registers it in `~/.claude/settings.json`. The window shows exactly what will change first; your existing settings and hooks are left alone, a backup is saved as `settings.json.bak`, and **Disconnect** removes it again.

Prefer the command line? Run the app's executable (for a source build, `src-tauri/target/release/ember`):

```bash
ember --connect       # register the hook
ember --status        # show what is registered
ember --disconnect    # remove it
```

### Claude Desktop Chat (macOS)

Ember detects when a Chat reply starts and finishes through the macOS Accessibility API. Click **Grant access** in the Setup window, then enable Ember under *System Settings → Privacy & Security → Accessibility*. It looks only for the Stop button and tool-status labels in the Claude window. It never reads or stores your messages.

## Platform support

| | macOS | Windows |
|---|---|---|
| Claude Code (all editors) | Yes | Yes |
| Claude Desktop Chat, automatic | Yes (Accessibility) | Not yet |
| Claude Desktop MCP activity (log watcher) | Yes | Yes |
| Dismiss review/attention when you return | Yes | Not yet (they time out) |

## Privacy and security

- Everything stays on your computer. Ember makes **no network requests** and has no telemetry or accounts.
- Hooks and the Accessibility watcher talk to Ember over `127.0.0.1:47821`. The server only accepts loopback requests and sends no CORS headers, so web pages cannot read or drive it. Any process on your own machine can still post a state; that is by design.
- The status text can show file names and commands. Set it to **Hidden**, or turn on **Hide Details**, when screen sharing.
- The only file Ember edits outside its own folder is `~/.claude/settings.json`, and only to add or remove its own hook entries.

See [SECURITY.md](SECURITY.md) to report a vulnerability.

## Using it

Right-click the character (or use the menu-bar / tray icon) for: Pause Animations, Always on Top, Lock Position, Click-Through Mode, Color, Status Text, Hide Details, Snap to Corner, Size, Preview State, Launch at Login, Setup & Status, Hide/Show and Quit.

- **Size:** Tiny 40 px to Huge 320 px, or **Custom (slider)** from 40 to 400 px. Hold Ctrl/Cmd/Option and scroll over the character to resize.
- **Move:** drag it anywhere. It stays inside the visible screen.
- **Click-Through** makes the character ignore the mouse; use the menu-bar/tray icon to turn it off.
- **Preview State** plays any state, and shows the crew with 2, 4 or 7 agents, so you can see the animations.

## How it works

Three signal sources feed one small state machine, which also counts sessions and sub-agents. A frontend renders the result.

```
Claude Code hooks ──► ember-hook ──────┐
Claude Desktop (Accessibility) ────────┼─► state machine ─► animated SVG overlay
Claude Desktop MCP logs ───────────────┘
```

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the event mapping, state timeouts and arbitration rules.

### Local API

```bash
curl -X POST 127.0.0.1:47821/state \
  -H 'content-type: application/json' \
  -d '{"source":"code","state":"coding","detail":"main.rs"}'
```

`source` is `code` or `chat`. `state` is one of `idle thinking reading searching coding running testing browsing planning delegating toolcall attention review error`. `GET /state` returns the current state plus `agents`, `working` and `review` counts. An unknown state returns `400`.

To have your own tool counted as a session or sub-agent, also send `session`, `event` (`PreToolUse`, `PostToolUse`, `Stop`, `SessionEnd`), `tool` (`Task`) and `tool_use_id`, as Claude Code's hooks do.

## Development

Requirements: Rust 1.82 or newer. macOS needs the Xcode command line tools; Windows needs the MSVC build tools and WebView2.

```bash
git clone https://github.com/blockpattern/ember.git
cd ember/src-tauri
cargo run                      # run the widget
cargo test --bins --features mcp   # unit tests
cargo fmt --check && cargo clippy --all-targets -- -D warnings
cargo build --release --bins   # ember and ember-hook (add --features mcp for ember-mcp)
```

The frontend is plain HTML, CSS and SVG in `src/`, with no build step. To iterate on the animations without the desktop shell, serve the folder and open it in a browser:

```bash
python3 -m http.server -d src 8000
# http://localhost:8000/index.html?state=review&size=240
# http://localhost:8000/index.html?state=idle&variant=bed
```

Contributions are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) first.

## Troubleshooting

**The pet never reacts to Claude Code.** Open **Setup & Status** and check the Claude Code card. If it says *Needs repair*, press Repair. Also check that `disableAllHooks` is not set in `settings.json` or a managed policy.

**Chat detection does nothing.** Confirm Ember is enabled under Accessibility, then run it with `EMBER_AX_DEBUG=1` to print node counts and generation transitions (never message text).

**macOS says the app is damaged or from an unidentified developer.** Releases are not signed yet. Approve it once under *System Settings → Privacy & Security → Open Anyway*, or run the `xattr` command in the Install section.

**Accessibility access stops working after an update.** Because the app is not signed with a stable certificate, macOS can treat each update as a new app. Remove Ember from the Accessibility list, add it again, and restart Ember.

**Uninstalling.** Click **Disconnect** in Setup & Status first so the hook entries are removed from `~/.claude/settings.json`, then delete the app. The leftover hook program in Ember's data folder is harmless.

## License

[MIT](LICENSE)
