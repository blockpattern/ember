# Architecture

Ember is a Tauri v2 app (Rust backend, plain HTML/CSS/SVG frontend) plus two tiny helper binaries.

```
src-tauri/src/
  main.rs          app entry, headless CLI (--connect / --disconnect / --status)
  state.rs         state machine, settings, timeouts, focus dismissal
  server.rs        local HTTP server on 127.0.0.1:47821
  ui.rs            native menu, tray, window placement, size, helper windows
  integrations.rs  install / health / permissions behind the Setup window
  chat_ax.rs       Claude Desktop Chat detection (macOS Accessibility API)
  watcher.rs       Claude Desktop MCP log watcher
  focus.rs         frontmost-app polling (macOS)
  sessions.rs      counts working sessions, in-flight sub-agents and unreviewed work
  hover.rs         polls the global cursor and tells the frontend when it is over the pet
  shared.rs        code shared with the helper binaries (HTTP post, hook install)
  bin/hook.rs      ember-hook: Claude Code hook -> state
  bin/mcp.rs       ember-mcp: optional stdio MCP status bridge
src/               frontend: index.html (pet), setup.html, settings.html, style.css, pet.js
```

## Data flow

1. A source produces an event: `{source, state, detail, app?}`.
   - **Claude Code**: `ember-hook` is registered for nine hook events. It reads the hook JSON from stdin, maps it to a state, and POSTs to the local server within a 50 ms budget. It always exits 0 so it can never break Claude Code.
   - **Claude Chat**: `chat_ax.rs` polls the Claude Desktop window through the Accessibility API.
   - **MCP activity**: `watcher.rs` tails Claude Desktop's MCP logs.
2. `state::apply_full` validates the state, records it, and emits a `state-changed` event.
3. The frontend sets `data-state` (and `data-variant` for idle) on `#root`; all motion is CSS.

## Hook event mapping

| Event / tool | State |
|---|---|
| `UserPromptSubmit`, `PostToolUse` | thinking |
| `Read`, `LS` | reading |
| `Grep`, `Glob` | searching |
| `Edit`, `Write`, `NotebookEdit` | coding |
| `Bash` with a test runner | testing |
| `Bash` otherwise | running |
| `WebSearch`, `WebFetch` | browsing |
| `Task` / `Agent` | delegating |
| `TodoWrite`, plan mode | planning |
| other / MCP tools | toolcall |
| `PermissionRequest`, `Notification`, `AskUserQuestion` | attention |
| `PostToolUseFailure`, `StopFailure` | error |
| `Stop` | review |
| `SessionEnd` | idle |

`Notification` events of type `idle_prompt` ("waiting for your input") are ignored so they do not knock the pet out of `review`.

## Sessions and sub-agents

The hook also sends `session_id`, the hook event name, the tool name and `tool_use_id`. `sessions.rs` keeps one record per session:

- **working**: set by any event, cleared by `Stop` / `StopFailure` / `SessionEnd` or after 10 minutes of silence.
- **agents**: a `Task` / `Agent` `PreToolUse` adds its `tool_use_id`; the matching `PostToolUse` or `PostToolUseFailure` removes it. `Stop` clears them all, and entries older than 30 minutes are dropped.
- **review**: set by `Stop`, cleared by new work in that session, by clicking the pet, or by coming back to the app (focus dismissal).

Claude Desktop Chat counts as one session with the fixed id `chat`. The three counts ride along on every `state-changed` event and on `GET /state`. While sub-agents are still running, a finished one does not drop the pet back to `thinking`; it stays in `delegating`.

## Status text

`Settings.status_text` is `auto`, `hover` or `off`. The frontend renders one card with a main line (`state · detail`) and an optional second line of counts. `auto` shows it briefly on activity and on hover, `hover` only while hovering, `off` never. Hover comes from `hover.rs`: the webview of an overlay app does not get mouse-move events when another app is active, so the backend compares the global cursor with the pet's rectangle (which depends on the snapped corner) and emits `hover-changed`. Set `EMBER_HOVER_DEBUG=1` to log transitions.

## Colour

`Settings.color` is `orange` or `white`. The frontend sets `data-skin` on `#root`, and `style.css` overrides the character's gradient stops and its few hard-coded outline colours for `white`. Props use their own colours, so adding a new colour means adding another block at the end of `style.css` (and a value in `PetColor`).

The crew of mini Embers (`#crew` in `index.html`, built in `pet.js`) is drawn from the `agents` count, independent of the main state.

## Timeouts

A state falls back to `idle` after this much silence: `thinking` 180 s (a streamed answer emits no hook events), tool states 60 s, `attention` 600 s, `review` 900 s, `error` 6 s. `review`, `error` and `attention` are also cleared by focus (below).

## Focus dismissal (macOS)

The hook sends the bundle id of the app Claude Code is running in (`__CFBundleIdentifier`). Once the frontmost app matches it (or, when unknown, a list of common terminals and editors) for about 3 s (`attention`: 6 s), `review`, `error` and `attention` return to idle. Clicking the pet also clears review and error.

## Arbitration between sources

Claude Code hooks and the Chat watcher can both see the same Claude Desktop window, because the Code tab has a Stop button too. Rules in `chat_ax.rs`:

- When generation starts, the Chat watcher only sets a state if the pet is idle, in review, or in error, or the current source is already `chat`. It never overrides a state driven by hooks.
- When generation ends (two consecutive polls without a Stop button), it sets `review`, and only if the current source is `chat`.

## Local server

`POST /state` (`source`: `code` or `chat`), `GET /state`, `GET /health`. Loopback only, no CORS, and requests with a non-loopback `Host` header are rejected (DNS-rebinding guard).

## Adding a state

1. Add it to `STATES` and `hold_secs` in `state.rs`, and to `STATES` in `bin/mcp.rs`.
2. Map the trigger in `bin/hook.rs` (`tool_state` / `map_event`) with a test.
3. Add the props and pose in `index.html` / `style.css`, a label in `pet.js`, and a Preview menu entry in `ui.rs`.

Click reactions live in `style.css` (`rx-*` keyframes) and `pet.js` (`REACT`). They must not rotate the character.
