//! Shared pet state: current source/state/detail, persisted settings, idle timers.

use crate::sessions::{self, Tracker};
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub const STATES: [&str; 14] = [
    "idle",
    "thinking",
    "reading",
    "searching",
    "coding",
    "running",
    "testing",
    "browsing",
    "planning",
    "delegating",
    "toolcall",
    "attention",
    "review",
    "error",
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

/// How much status text Ember shows next to the character.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum StatusText {
    /// A short label whenever the state changes, plus the hover card.
    #[default]
    Auto,
    /// Nothing until the mouse is over the character.
    Hover,
    /// No text at all: the animations speak for themselves.
    Off,
}

/// Ember's colour.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum PetColor {
    #[default]
    Orange,
    White,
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
    pub status_text: StatusText,
    pub color: PetColor,
    /// Legacy on/off flag from v0.1.0; migrated into `status_text` on load.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bubble: Option<bool>,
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
            status_text: StatusText::Auto,
            color: PetColor::Orange,
            bubble: None,
            hidden: false,
            pos: None,
            onboarded: false,
            code_connected: false,
            hide_details: false,
        }
    }
}

impl Settings {
    /// Fold settings saved by older versions into the current shape.
    pub fn migrate(&mut self) {
        if let Some(on) = self.bubble.take() {
            if !on {
                self.status_text = StatusText::Off;
            }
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
    /// App the current event came from (bundle id), and when it first became frontmost.
    pub host: Option<String>,
    pub focus_since: Option<Instant>,
    /// Sessions / sub-agents / unreviewed work, from hook metadata.
    pub tracker: Tracker,
    /// Menu preview of the crew of mini Embers: (count, until).
    pub preview_agents: Option<(u32, Instant)>,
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
            host: None,
            focus_since: None,
            tracker: Tracker::default(),
            preview_agents: None,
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
    /// Sub-agents running right now.
    pub agents: u32,
    /// Sessions working on a reply right now.
    pub working: u32,
    /// Finished sessions you have not looked at yet.
    pub review: u32,
}

#[derive(Clone, Serialize)]
pub struct ConfigPayload {
    pub paused: bool,
    pub status_text: StatusText,
    pub color: PetColor,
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
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

pub fn header_text(p: &StatePayload) -> String {
    format!(
        "Source: {} | State: {}",
        source_label(&p.source),
        state_label(&p.state)
    )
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
    apply_full(app, source, state, detail, variant, None)
}

pub const CLAUDE_DESKTOP: &str = "com.anthropic.claudefordesktop";

pub fn apply_full(
    app: &AppHandle,
    source: &str,
    state: &str,
    detail: Option<String>,
    variant: Option<String>,
    host: Option<String>,
) -> bool {
    apply_meta(app, source, state, detail, variant, host, &Meta::default())
}

/// Extra facts about an event that let Ember count sessions and sub-agents.
#[derive(Default, Clone)]
pub struct Meta {
    pub session: Option<String>,
    pub event: Option<String>,
    pub tool: Option<String>,
    pub tool_use_id: Option<String>,
}

pub fn apply_meta(
    app: &AppHandle,
    source: &str,
    state: &str,
    detail: Option<String>,
    variant: Option<String>,
    host: Option<String>,
    meta: &Meta,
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
    let mut detail = detail.map(|d| clip(&d, 80)).filter(|d| !d.is_empty());
    let payload = {
        let sh = app.state::<Shared>();
        let mut g = sh.lock();
        let agent_ended = g.tracker.record(
            sessions::Event {
                source,
                state: &state,
                session: meta.session.as_deref(),
                event: meta.event.as_deref(),
                tool: meta.tool.as_deref(),
                tool_use_id: meta.tool_use_id.as_deref(),
            },
            Instant::now(),
        );
        // One agent finished but others still run: the main loop is still waiting on them.
        if agent_ended && state == "thinking" && g.tracker.counts().agents > 0 {
            state = "delegating".into();
            detail = None;
        }
        g.source = source.to_string();
        g.state = state;
        g.detail = if g.settings.hide_details {
            None
        } else {
            detail
        };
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
        g.host = if source == "chat" {
            Some(CLAUDE_DESKTOP.to_string())
        } else {
            host
        };
        g.focus_since = None;
        let mut p = payload_of(&g);
        p.variant = variant;
        p
    };
    publish(app, &payload);
    true
}

fn payload_of(g: &Inner) -> StatePayload {
    let c = g.tracker.counts();
    let agents = match g.preview_agents {
        Some((n, until)) if Instant::now() < until => n,
        _ => c.agents,
    };
    StatePayload {
        source: g.source.clone(),
        state: g.state.clone(),
        detail: g.detail.clone(),
        variant: None,
        agents,
        working: c.working,
        review: c.review,
    }
}

fn publish(app: &AppHandle, p: &StatePayload) {
    let _ = app.emit("state-changed", p);
    crate::ui::refresh_header(app, p);
}

pub fn config_of(s: &Settings) -> ConfigPayload {
    ConfigPayload {
        paused: s.paused,
        status_text: s.status_text,
        color: s.color,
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
    Snapshot {
        state: payload_of(&g),
        config: config_of(&g.settings),
    }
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
        if changed.is_some() && cur == "review" {
            g.tracker.ack();
        }
        let preview_over = g.preview_agents.is_some_and(|(_, t)| Instant::now() >= t);
        if preview_over {
            g.preview_agents = None;
        }
        let pruned = g.tracker.prune(Instant::now());
        let changed = changed.or_else(|| (pruned || preview_over).then(|| payload_of(&g)));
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

/// The user has looked at the finished work (clicked the pet, or came back to the app).
pub fn acknowledge(app: &AppHandle) {
    app.state::<Shared>().lock().tracker.ack();
}

/// Show `n` mini Embers for a few seconds (Preview menu).
pub fn preview_agents(app: &AppHandle, n: u32) {
    let p = {
        let sh = app.state::<Shared>();
        let mut g = sh.lock();
        g.preview_agents = Some((n, Instant::now() + Duration::from_secs(12)));
        g.source = "preview".into();
        g.state = "delegating".into();
        g.detail = None;
        g.last_event = Instant::now();
        payload_of(&g)
    };
    publish(app, &p);
}

pub fn last_seen(app: &AppHandle) -> (Option<u64>, Option<u64>) {
    let sh = app.state::<Shared>();
    let g = sh.lock();
    (g.last_code, g.last_chat)
}

// ---------------------------------------------------------------- focus dismissal

/// Apps that count as "where Claude lives" when the event didn't say which one.
const GENERIC_HOSTS: [&str; 16] = [
    "com.apple.Terminal",
    "com.googlecode.iterm2",
    "com.microsoft.VSCode",
    "com.microsoft.VSCodeInsiders",
    "com.todesktop.230313mzl4w4u92",
    "com.exafunction.windsurf",
    "dev.zed.Zed",
    "com.mitchellh.ghostty",
    "dev.warp.Warp-Stable",
    "net.kovidgoyal.kitty",
    "org.alacritty",
    "co.zeit.hyper",
    "com.github.wez.wezterm",
    "com.apple.dt.Xcode",
    CLAUDE_DESKTOP,
    "com.vscodium",
];

fn host_matches(front: &str, host: Option<&str>) -> bool {
    match host {
        Some(h) => front == h,
        None => GENERIC_HOSTS.contains(&front) || front.starts_with("com.jetbrains."),
    }
}

/// How long the user must stay in the right app before the pet decides they've
/// "come to look". `None`: this state is never dismissed by focus.
fn dwell_secs(state: &str) -> Option<u64> {
    match state {
        "review" | "error" => Some(3),
        "attention" => Some(6),
        _ => None,
    }
}

/// Pure decision: has the user been in the host app long enough?
pub fn focus_dismisses(
    state: &str,
    host: Option<&str>,
    front: Option<&str>,
    focused_for: Option<Duration>,
) -> bool {
    match (dwell_secs(state), front, focused_for) {
        (Some(need), Some(f), Some(d)) => host_matches(f, host) && d.as_secs() >= need,
        _ => false,
    }
}

/// Called ~2x/second with the frontmost app's bundle id.
pub fn focus_tick(app: &AppHandle, front: Option<&str>) {
    let dismissed = {
        let sh = app.state::<Shared>();
        let mut g = sh.lock();
        if dwell_secs(&g.state).is_none() {
            g.focus_since = None;
            return;
        }
        let on_host = front.is_some_and(|f| host_matches(f, g.host.as_deref()));
        if !on_host {
            g.focus_since = None;
            return;
        }
        let since = *g.focus_since.get_or_insert_with(Instant::now);
        if focus_dismisses(&g.state, g.host.as_deref(), front, Some(since.elapsed())) {
            g.tracker.ack();
            g.state = "idle".into();
            g.detail = None;
            g.focus_since = None;
            Some(payload_of(&g))
        } else {
            None
        }
    };
    if let Some(p) = dismissed {
        publish(app, &p);
    }
}

#[cfg(test)]
mod focus_tests {
    use super::*;

    const S3: Option<Duration> = Some(Duration::from_secs(3));
    const S1: Option<Duration> = Some(Duration::from_secs(1));

    #[test]
    fn review_clears_after_dwell_in_host() {
        assert!(focus_dismisses(
            "review",
            Some("com.microsoft.VSCode"),
            Some("com.microsoft.VSCode"),
            S3
        ));
        assert!(!focus_dismisses(
            "review",
            Some("com.microsoft.VSCode"),
            Some("com.microsoft.VSCode"),
            S1
        ));
        assert!(!focus_dismisses(
            "review",
            Some("com.microsoft.VSCode"),
            Some("com.apple.Terminal"),
            S3
        ));
    }

    #[test]
    fn unknown_host_uses_generic_list() {
        assert!(focus_dismisses(
            "review",
            None,
            Some("com.apple.Terminal"),
            S3
        ));
        assert!(focus_dismisses(
            "error",
            None,
            Some("com.jetbrains.intellij"),
            S3
        ));
        assert!(!focus_dismisses(
            "review",
            None,
            Some("com.apple.Safari"),
            S3
        ));
    }

    #[test]
    fn only_waiting_states_are_dismissed() {
        assert!(!focus_dismisses(
            "coding",
            None,
            Some("com.apple.Terminal"),
            S3
        ));
        assert!(!focus_dismisses(
            "idle",
            None,
            Some("com.apple.Terminal"),
            S3
        ));
        assert!(!focus_dismisses(
            "attention",
            None,
            Some("com.apple.Terminal"),
            S3
        )); // needs 6s
    }
}

#[cfg(test)]
mod settings_tests {
    use super::*;

    fn load(json: &str) -> Settings {
        let mut s: Settings = serde_json::from_str(json).expect("valid settings json");
        s.migrate();
        s
    }

    #[test]
    fn new_settings_default_to_orange_and_auto_status() {
        let s = load("{}");
        assert_eq!(s.color, PetColor::Orange);
        assert_eq!(s.status_text, StatusText::Auto);
    }

    #[test]
    fn color_round_trips() {
        let s = load(r#"{"color":"white"}"#);
        assert_eq!(s.color, PetColor::White);
        let again: Settings = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
        assert_eq!(again.color, PetColor::White);
    }

    #[test]
    fn legacy_bubble_flag_is_migrated() {
        assert_eq!(
            load(r#"{"bubble":false,"size":150}"#).status_text,
            StatusText::Off
        );
        assert_eq!(load(r#"{"bubble":true}"#).status_text, StatusText::Auto);
        let migrated = load(r#"{"bubble":false}"#);
        assert!(migrated.bubble.is_none());
        assert!(!serde_json::to_string(&migrated).unwrap().contains("bubble"));
    }
}
