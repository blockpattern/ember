# Contributing to Ember

Thanks for helping out. Bug reports, animation ideas and pull requests are all welcome.

## Getting set up

You need Rust 1.82 or newer (macOS: Xcode command line tools; Windows: MSVC build tools and WebView2).

```bash
cd src-tauri
cargo run                                       # run the widget
cargo test --bins --features mcp                # unit tests
cargo fmt --check                               # formatting
cargo clippy --all-targets --features mcp -- -D warnings  # lints
```

CI runs the same checks on macOS and Windows.

The frontend in `src/` has no build step. Serve it (`python3 -m http.server -d src 8000`) and open `index.html?state=coding&size=240` to work on animations in a normal browser. Without `?state=` it cycles through every state.

## Where things live

[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) has the module map, the event-to-state table and a checklist for adding a state.

The two heuristics most likely to need tuning as Claude's apps change:

- `src-tauri/src/chat_ax.rs`: how the Claude Desktop window is classified (Stop button and tool-status labels).
- `src-tauri/src/watcher.rs`: how MCP log lines are classified.

Both have unit tests over synthetic input; please add a case when you change them.

## Pull requests

- Keep a PR focused on one change, and describe what you saw before and after (a short screen recording is ideal for animation changes).
- Add or update tests for logic changes.
- Make sure `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test --bins` pass.
- Use [Conventional Commits](https://www.conventionalcommits.org/) for commit messages, for example `feat: add a stretch idle variant` or `fix: keep the pet inside the screen after a resize`.
- Update `CHANGELOG.md` under *Unreleased* for user-visible changes.

## Privacy rules for contributions

Ember must stay local-only. Do not add network calls, telemetry, or code that reads or stores message content. Anything that edits files outside Ember's own folder must be opt-in, show what it will change, and be reversible.

## Releasing (maintainers)

```bash
scripts/bump-version.sh 0.2.0      # updates Cargo.toml, tauri.conf.json, package.json, Cargo.lock
# move the Unreleased notes in CHANGELOG.md under "## [0.2.0]", then:
git commit -am "chore: release v0.2.0"
git tag v0.2.0 && git push origin main v0.2.0
```

The *Release* workflow builds a macOS (Apple Silicon and Intel) `.dmg` and a Windows installer, checks that the tag matches the app version, and attaches everything plus `SHA256SUMS.txt` to a **draft** GitHub release. Review it, then publish it. Run the workflow manually from the Actions tab with no tag to test the builds without creating a release.

To build an installer locally: `scripts/prepare-sidecar.sh && cd src-tauri && cargo tauri build --bundles dmg --config tauri.bundle.conf.json` (use `--bundles nsis` on Windows; needs `cargo install tauri-cli --version "^2" --locked`).
