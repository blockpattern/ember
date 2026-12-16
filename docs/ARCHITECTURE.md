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
