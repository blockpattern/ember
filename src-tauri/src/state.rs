//! Shared pet state: current source/state/detail, persisted settings, idle timers.

use serde::{Deserialize, Serialize};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub const STATES: [&str; 14] = [
    "idle", "thinking", "reading", "searching", "coding", "running", "testing", "browsing",
    "planning", "delegating", "toolcall", "attention", "review", "error",
];

pub const MIN_SIZE: u32 = 40;
pub const MAX_SIZE: u32 = 400;

/// Seconds of silence before a state falls back to idle. Long for `thinking`
/// (a streamed answer emits no hook events), very long for the states that
/// wait on the user.
fn hold_secs(state: &str) -> u64 {
    match state {
        "thinking" => 180,
        "attention" => 600,
        "review" => 900,
        "error" => 6,
        _ => 60, // tool states: a long Bash command can be quiet for a while
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub corner: Corner,
    pub size: u32,
    pub paused: bool,
    pub always_on_top: bool,
    pub locked: bool,
    pub click_through: bool,
    pub bubble: bool,
    pub hidden: bool,
    /// Last physical window position (set when the user drags or snaps).
    pub pos: Option<(i32, i32)>,
    /// First-run setup finished (or skipped).
    pub onboarded: bool,
    /// The user connected Claude Code from Setup; enables silent self-repair.
    pub code_connected: bool,
    /// Never show file names / commands in the status pill (screen sharing).
    pub hide_details: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            corner: Corner::BottomRight,
            size: 120,
            paused: false,
            always_on_top: true,
            locked: false,
            click_through: false,
            bubble: true,
            hidden: false,
            pos: None,
            onboarded: false,
            code_connected: false,
            hide_details: false,
        }
    }
}

pub struct Inner {
    pub settings: Settings,
    pub source: String,
    pub state: String,
    pub detail: Option<String>,
    pub last_event: Instant,
    pub dirty: bool,
    /// Unix seconds of the last event per source (for the Setup health panel).
    pub last_code: Option<u64>,
    pub last_chat: Option<u64>,
}

pub struct Shared(pub Mutex<Inner>);

impl Shared {
    pub fn new(settings: Settings) -> Self {
        Shared(Mutex::new(Inner {
            settings,
            source: "none".into(),
            state: "idle".into(),
            detail: None,
            last_event: Instant::now(),
            dirty: false,
            last_code: None,
            last_chat: None,
        }))
    }
    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Clone, Serialize)]
pub struct StatePayload {
    pub source: String,
    pub state: String,
    pub detail: Option<String>,
    /// Only set by the Preview menu (e.g. idle -> "bed").
    pub variant: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct ConfigPayload {
    pub paused: bool,
    pub bubble: bool,
    pub locked: bool,
    pub size: u32,
    pub corner: Corner,
}

#[derive(Serialize)]
pub struct Snapshot {
    pub state: StatePayload,
    pub config: ConfigPayload,
}

pub fn source_label(source: &str) -> &'static str {
    match source {
        "code" => "Claude Code",
        "chat" => "Claude Chat",
        "preview" => "Preview",
        _ => "—",
    }
}

pub fn state_label(state: &str) -> String {
    let mut c = state.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

pub fn header_text(p: &StatePayload) -> String {
    format!("Source: {} | State: {}", source_label(&p.source), state_label(&p.state))
}

fn clip(s: &str, max: usize) -> String {
    let t = s.lines().next().unwrap_or("").trim();
    t.chars().take(max).collect()
}

/// Apply an incoming event. Returns false if the state name is unknown.
pub fn apply(app: &AppHandle, source: &str, state: &str, detail: Option<String>) -> bool {
    apply_with(app, source, state, detail, None)
}

pub fn apply_with(
    app: &AppHandle,
    source: &str,
    state: &str,
    detail: Option<String>,
    variant: Option<String>,
) -> bool {
    let mut state = state.trim().to_lowercase();
    let mut variant = variant;
    if state == "sleeping" {
        state = "idle".into();
        variant = variant.or(Some("bed".into()));
    }
    if !STATES.contains(&state.as_str()) {
        return false;
    }
    let detail = detail.map(|d| clip(&d, 80)).filter(|d| !d.is_empty());
    let payload = {
        let sh = app.state::<Shared>();
        let mut g = sh.lock();
        g.source = source.to_string();
        g.state = state;
        g.detail = if g.settings.hide_details { None } else { detail };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .ok();
        match source {
            "code" => g.last_code = now,
            "chat" => g.last_chat = now,
            _ => {}
        }
        g.last_event = Instant::now();
        let mut p = payload_of(&g);
        p.variant = variant;
        p
    };
    publish(app, &payload);
    true
}

fn payload_of(g: &Inner) -> StatePayload {
    StatePayload {
        source: g.source.clone(),
        state: g.state.clone(),
        detail: g.detail.clone(),
        variant: None,
    }
}

fn publish(app: &AppHandle, p: &StatePayload) {
    let _ = app.emit("state-changed", p);
    crate::ui::refresh_header(app, p);
}

pub fn config_of(s: &Settings) -> ConfigPayload {
    ConfigPayload {
        paused: s.paused,
        bubble: s.bubble,
        locked: s.locked,
        size: s.size,
        corner: s.corner,
    }
}

/// Current source/state/detail.
pub fn current(app: &AppHandle) -> StatePayload {
    payload_of(&app.state::<Shared>().lock())
}

pub fn snapshot(app: &AppHandle) -> Snapshot {
    let sh = app.state::<Shared>();
    let g = sh.lock();
    Snapshot { state: payload_of(&g), config: config_of(&g.settings) }
}

pub fn emit_config(app: &AppHandle) {
    let cfg = {
        let sh = app.state::<Shared>();
        let g = sh.lock();
        config_of(&g.settings)
    };
    let _ = app.emit("config-changed", cfg);
}

/// Mutate settings, mark them for persistence.
pub fn update_settings(app: &AppHandle, f: impl FnOnce(&mut Settings)) {
    let sh = app.state::<Shared>();
    let mut g = sh.lock();
    f(&mut g.settings);
    g.dirty = true;
}

pub fn settings(app: &AppHandle) -> Settings {
    app.state::<Shared>().lock().settings.clone()
}

/// 1 Hz housekeeping: idle / sleeping fallbacks and debounced settings save.
pub fn spawn_timer(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tick.tick().await;
            step(&app);
        }
    });
}

fn step(app: &AppHandle) {
    let (changed, to_save) = {
        let sh = app.state::<Shared>();
        let mut g = sh.lock();
        let elapsed = g.last_event.elapsed().as_secs();
        let cur = g.state.clone();
        let next = (cur != "idle" && elapsed >= hold_secs(&cur)).then_some("idle");
        let changed = next.map(|n| {
            g.state = n.to_string();
            g.detail = None;
            payload_of(&g)
        });
        let to_save = if g.dirty {
            g.dirty = false;
            Some(g.settings.clone())
        } else {
            None
        };
        (changed, to_save)
    };
    if let Some(p) = changed {
        publish(app, &p);
    }
    if let Some(s) = to_save {
        crate::ui::save_settings(app, &s);
    }
}

pub fn last_seen(app: &AppHandle) -> (Option<u64>, Option<u64>) {
    let sh = app.state::<Shared>();
    let g = sh.lock();
    (g.last_code, g.last_chat)
}
