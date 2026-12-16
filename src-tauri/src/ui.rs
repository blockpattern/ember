//! Native menu (shared by the right-click popup and the tray icon), window
//! placement and settings persistence.

use crate::state::{self, Corner, PetColor, Settings, Snapshot, StatePayload, StatusText};
use tauri::menu::{
    CheckMenuItem, CheckMenuItemBuilder, ContextMenu, Menu, MenuBuilder, MenuItem, MenuItemBuilder,
    SubmenuBuilder,
};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, WebviewWindow, Wry};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_store::StoreExt;

const MARGIN: f64 = 24.0;
const PILL_H: f64 = 56.0;

/// Window is at least wide enough for the status pill.
fn win_w(size: f64) -> f64 {
    (size + 24.0).max(200.0)
}

pub struct Handles {
    menu: Menu<Wry>,
    header: MenuItem<Wry>,
    pause: CheckMenuItem<Wry>,
    top: CheckMenuItem<Wry>,
    lock: CheckMenuItem<Wry>,
    click: CheckMenuItem<Wry>,
    status: [(StatusText, CheckMenuItem<Wry>); 3],
    color: [(PetColor, CheckMenuItem<Wry>); 2],
    hide: CheckMenuItem<Wry>,
    autostart: CheckMenuItem<Wry>,
    visibility: MenuItem<Wry>,
    tray: TrayIcon<Wry>,
}

// ------------------------------------------------------------- commands

#[tauri::command]
pub fn show_context_menu(app: AppHandle, window: WebviewWindow) {
    if let Some(h) = app.try_state::<Handles>() {
        let _ = h.menu.popup(window.as_ref().window());
    }
}

#[tauri::command]
pub fn set_size(app: AppHandle, size: u32) {
    set_size_inner(&app, size);
}

/// The user clicked the pet while it showed `review` / `error`: they've seen it.
#[tauri::command]
pub fn ack_pet(app: AppHandle) {
    let cur = state::current(&app);
    state::acknowledge(&app);
    if matches!(cur.state.as_str(), "review" | "error") {
        state::apply(&app, &cur.source, "idle", None);
    }
}

#[tauri::command]
pub fn open_size_window(app: AppHandle) {
    open_size_win(&app);
}

#[tauri::command]
pub fn get_snapshot(app: AppHandle) -> Snapshot {
    state::snapshot(&app)
}

// ------------------------------------------------------------- settings

pub fn load_settings(app: &AppHandle) -> Settings {
    let mut s: Settings = app
        .store("settings.json")
        .ok()
        .and_then(|st| st.get("settings"))
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    s.migrate();
    s
}

fn color_id(c: PetColor) -> &'static str {
    match c {
        PetColor::Orange => "orange",
        PetColor::White => "white",
    }
}

fn color_from_id(id: &str) -> PetColor {
    match id {
        "white" => PetColor::White,
        _ => PetColor::Orange,
    }
}

/// Change Ember's colour from the menu or the Setup window, keeping both in sync.
pub fn set_color(app: &AppHandle, color: PetColor) {
    state::update_settings(app, |s| s.color = color);
    if let Some(h) = app.try_state::<Handles>() {
        for (c, item) in &h.color {
            let _ = item.set_checked(*c == color);
        }
    }
    state::emit_config(app);
}

fn status_id(m: StatusText) -> &'static str {
    match m {
        StatusText::Auto => "auto",
        StatusText::Hover => "hover",
        StatusText::Off => "off",
    }
}

fn status_from_id(id: &str) -> StatusText {
    match id {
        "hover" => StatusText::Hover,
        "off" => StatusText::Off,
        _ => StatusText::Auto,
    }
}

/// Change the status-text mode from the menu or the Setup window, keeping both in sync.
pub fn set_status_text(app: &AppHandle, mode: StatusText) {
    state::update_settings(app, |s| s.status_text = mode);
    if let Some(h) = app.try_state::<Handles>() {
        for (m, item) in &h.status {
            let _ = item.set_checked(*m == mode);
        }
    }
    state::emit_config(app);
}

pub fn save_settings(app: &AppHandle, s: &Settings) {
    if let Ok(store) = app.store("settings.json") {
        if let Ok(v) = serde_json::to_value(s) {
            store.set("settings", v);
            let _ = store.save();
        }
    }
}

// ----------------------------------------------------------------- menu

pub fn setup(app: &AppHandle, s: &Settings) -> tauri::Result<()> {
    let header = MenuItemBuilder::with_id("header", "Source: — | State: Idle")
        .enabled(false)
        .build(app)?;
    let check = |id: &str, label: &str, on: bool| {
        CheckMenuItemBuilder::with_id(id, label)
            .checked(on)
            .build(app)
    };
    let pause = check("pause", "Pause Animations", s.paused)?;
    let top = check("top", "Always on Top", s.always_on_top)?;
    let lock = check("lock", "Lock Position", s.locked)?;
    let click = check("click", "Click-Through Mode", s.click_through)?;
    let status = [
        (StatusText::Auto, "Show on Activity"),
        (StatusText::Hover, "Only on Hover"),
        (StatusText::Off, "Hidden"),
    ]
    .map(|(mode, label)| {
        let id = format!("status:{}", status_id(mode));
        (
            mode,
            check(&id, label, s.status_text == mode).expect("menu item"),
        )
    });
    let hide = check("hide", "Hide Details (screen sharing)", s.hide_details)?;
    let color = [(PetColor::Orange, "Orange"), (PetColor::White, "White")].map(|(c, label)| {
        let id = format!("color:{}", color_id(c));
        (c, check(&id, label, s.color == c).expect("menu item"))
    });
    let setup = MenuItemBuilder::with_id("setup", "Setup & Status…").build(app)?;
    let autostart = check(
        "autostart",
        "Launch at Login",
        app.autolaunch().is_enabled().unwrap_or(false),
    )?;
    let visibility = MenuItemBuilder::with_id(
        "visibility",
        if s.hidden {
            "Show Widget"
        } else {
            "Hide Widget"
        },
    )
    .build(app)?;
    let quit = MenuItemBuilder::with_id("quit", "Quit").build(app)?;

    let corner_menu = SubmenuBuilder::new(app, "Snap to Corner")
        .text("corner:br", "Bottom Right")
        .text("corner:bl", "Bottom Left")
        .text("corner:tr", "Top Right")
        .text("corner:tl", "Top Left")
        .build()?;
    let size_menu = SubmenuBuilder::new(app, "Size")
        .text("size:40", "Tiny 40px")
        .text("size:80", "Small 80px")
        .text("size:120", "Medium 120px")
        .text("size:160", "Large 160px")
        .text("size:240", "Extra Large 240px")
        .text("size:320", "Huge 320px")
        .separator()
        .text("size:custom", "Custom (slider)…")
        .build()?;
    let color_menu = SubmenuBuilder::new(app, "Color")
        .item(&color[0].1)
        .item(&color[1].1)
        .build()?;
    let status_menu = SubmenuBuilder::new(app, "Status Text")
        .item(&status[0].1)
        .item(&status[1].1)
        .item(&status[2].1)
        .build()?;
    let preview_menu = SubmenuBuilder::new(app, "Preview State")
        .text("preview:idle", "Idle (random)")
        .text("preview:idle:bed", "Idle: Bed")
        .text("preview:idle:phone", "Idle: Phone")
        .text("preview:idle:coffee", "Idle: Coffee")
        .separator()
        .text("preview:thinking", "Thinking")
        .text("preview:reading", "Reading")
        .text("preview:searching", "Searching Files")
        .text("preview:coding", "Coding")
        .text("preview:running", "Running Command")
        .text("preview:testing", "Testing")
        .text("preview:browsing", "Browsing")
        .text("preview:planning", "Planning")
        .text("preview:delegating", "Delegating")
        .text("preview:toolcall", "Tool Call")
        .text("preview:attention", "Attention")
        .text("preview:review", "Ready for Review")
        .text("preview:error", "Error")
        .separator()
        .text("preview:agents:2", "Running 2 Agents")
        .text("preview:agents:4", "Running 4 Agents")
        .text("preview:agents:7", "Running 7 Agents")
        .build()?;

    let menu = MenuBuilder::new(app)
        .item(&header)
        .separator()
        .item(&pause)
        .item(&top)
        .item(&lock)
        .item(&click)
        .item(&color_menu)
        .item(&status_menu)
        .item(&hide)
        .separator()
        .item(&corner_menu)
        .item(&size_menu)
        .item(&preview_menu)
        .separator()
        .item(&autostart)
        .item(&setup)
        .item(&visibility)
        .separator()
        .item(&quit)
        .build()?;

    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("Ember")
        .menu(&menu);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    let tray = tray.build(app)?;

    app.on_menu_event(|app, ev| on_menu(app, ev.id().as_ref()));
    app.manage(Handles {
        menu,
        header,
        pause,
        top,
        lock,
        click,
        status,
        color,
        hide,
        autostart,
        visibility,
        tray,
    });
    Ok(())
}

pub fn refresh_header(app: &AppHandle, p: &StatePayload) {
    if let Some(h) = app.try_state::<Handles>() {
        let text = state::header_text(p);
        let _ = h.header.set_text(&text);
        let _ = h.tray.set_tooltip(Some(&text));
    }
}

fn on_menu(app: &AppHandle, id: &str) {
    let Some(h) = app.try_state::<Handles>() else {
        return;
    };
    let checked = |c: &CheckMenuItem<Wry>| c.is_checked().unwrap_or(false);
    match id {
        "pause" => {
            let v = checked(&h.pause);
            state::update_settings(app, |s| s.paused = v);
            state::emit_config(app);
        }
        "top" => {
            let v = checked(&h.top);
            state::update_settings(app, |s| s.always_on_top = v);
            if let Some(w) = window(app) {
                let _ = w.set_always_on_top(v);
            }
        }
        "lock" => {
            let v = checked(&h.lock);
            state::update_settings(app, |s| s.locked = v);
            state::emit_config(app);
        }
        "click" => {
            let v = checked(&h.click);
            state::update_settings(app, |s| s.click_through = v);
            if let Some(w) = window(app) {
                let _ = w.set_ignore_cursor_events(v);
            }
        }
        "hide" => {
            let v = checked(&h.hide);
            state::update_settings(app, |s| s.hide_details = v);
        }
        "setup" => open_setup_win(app),
        "autostart" => {
            let al = app.autolaunch();
            let r = if checked(&h.autostart) {
                al.enable()
            } else {
                al.disable()
            };
            if let Err(e) = r {
                eprintln!("[ember] autostart: {e}");
            }
            let _ = h.autostart.set_checked(al.is_enabled().unwrap_or(false));
        }
        "visibility" => {
            let hidden = !state::settings(app).hidden;
            state::update_settings(app, |s| s.hidden = hidden);
            apply_visibility(app, hidden);
        }
        "quit" => {
            state::update_settings(app, |_| {});
            save_settings(app, &state::settings(app));
            app.exit(0);
        }
        _ => {
            if let Some(c) = id.strip_prefix("corner:") {
                let corner = match c {
                    "bl" => Corner::BottomLeft,
                    "tr" => Corner::TopRight,
                    "tl" => Corner::TopLeft,
                    _ => Corner::BottomRight,
                };
                state::update_settings(app, |s| s.corner = corner);
                state::emit_config(app);
                snap(app, corner);
            } else if let Some(n) = id.strip_prefix("size:") {
                if n == "custom" {
                    open_size_win(app);
                } else if let Ok(px) = n.parse::<u32>() {
                    set_size_inner(app, px);
                }
            } else if let Some(c) = id.strip_prefix("color:") {
                set_color(app, color_from_id(c));
            } else if let Some(mode) = id.strip_prefix("status:") {
                set_status_text(app, status_from_id(mode));
            } else if let Some(n) = id.strip_prefix("preview:agents:") {
                state::preview_agents(app, n.parse().unwrap_or(3));
            } else if let Some(rest) = id.strip_prefix("preview:") {
                let mut it = rest.splitn(2, ':');
                let st = it.next().unwrap_or("idle");
                let variant = it.next().map(String::from);
                state::apply_with(app, "preview", st, None, variant);
            }
        }
    }
}

// --------------------------------------------------------------- window

pub fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

fn apply_visibility(app: &AppHandle, hidden: bool) {
    if let Some(w) = window(app) {
        let _ = if hidden { w.hide() } else { w.show() };
    }
    if let Some(h) = app.try_state::<Handles>() {
        let _ = h
            .visibility
            .set_text(if hidden { "Show Widget" } else { "Hide Widget" });
    }
}

pub fn fit_window(app: &AppHandle) {
    let size = state::settings(app).size as f64;
    if let Some(w) = window(app) {
        let _ = w.set_size(LogicalSize::new(win_w(size), size + PILL_H));
    }
}

/// Resize while keeping the corner the pet is anchored to in place.
fn set_size_inner(app: &AppHandle, size: u32) {
    let size = size.clamp(state::MIN_SIZE, state::MAX_SIZE);
    let s = state::settings(app);
    if s.size == size {
        return;
    }
    let Some(w) = window(app) else { return };
    let before = (w.outer_position().ok(), w.outer_size().ok());
    state::update_settings(app, |st| st.size = size);
    fit_window(app);
    if let (Some(p), Some(old)) = (before.0, before.1) {
        if let Ok(new) = w.outer_size() {
            let right = matches!(s.corner, Corner::BottomRight | Corner::TopRight);
            let bottom = matches!(s.corner, Corner::BottomRight | Corner::BottomLeft);
            let x = if right {
                p.x + old.width as i32 - new.width as i32
            } else {
                p.x
            };
            let y = if bottom {
                p.y + old.height as i32 - new.height as i32
            } else {
                p.y
            };
            let _ = w.set_position(PhysicalPosition::new(x, y));
        }
    }
    clamp(app);
    state::emit_config(app);
}

fn open_size_win(app: &AppHandle) {
    open_win(
        app,
        "settings",
        "settings.html",
        "Pet Size",
        340.0,
        168.0,
        true,
    );
}

pub fn open_setup_win(app: &AppHandle) {
    open_win(
        app,
        "setup",
        "setup.html",
        "Setup & Status",
        460.0,
        640.0,
        false,
    );
}

pub fn sync_autostart_item(app: &AppHandle, on: bool) {
    if let Some(h) = app.try_state::<Handles>() {
        let _ = h.autostart.set_checked(on);
    }
}

pub fn sync_hide_item(app: &AppHandle, on: bool) {
    if let Some(h) = app.try_state::<Handles>() {
        let _ = h.hide.set_checked(on);
    }
}

fn open_win(
    app: &AppHandle,
    label: &'static str,
    url: &'static str,
    title: &'static str,
    w: f64,
    h: f64,
    on_top: bool,
) {
    let app = app.clone();
    // Window creation from a menu callback can deadlock on Windows: use a thread.
    std::thread::spawn(move || {
        if let Some(win) = app.get_webview_window(label) {
            let _ = win.show();
            let _ = win.set_focus();
            return;
        }
        let r = tauri::WebviewWindowBuilder::new(&app, label, tauri::WebviewUrl::App(url.into()))
            .title(title)
            .inner_size(w, h)
            .resizable(false)
            .minimizable(false)
            .maximizable(false)
            .always_on_top(on_top)
            .center()
            .build();
        match r {
            Ok(win) => {
                let _ = win.set_focus();
            }
            Err(e) => eprintln!("[ember] {label} window: {e}"),
        }
    });
}

/// Work-area bounds (x, y, w, h) in physical px of the monitor the window is on.
fn bounds(w: &WebviewWindow) -> Option<(i32, i32, i32, i32)> {
    let m = w
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| w.primary_monitor().ok().flatten())?;
    let wa = m.work_area();
    Some((
        wa.position.x,
        wa.position.y,
        wa.size.width as i32,
        wa.size.height as i32,
    ))
}

pub fn snap(app: &AppHandle, corner: Corner) {
    let Some(w) = window(app) else { return };
    let (Some((bx, by, bw, bh)), Ok(ws)) = (bounds(&w), w.outer_size()) else {
        return;
    };
    let m = (MARGIN * w.scale_factor().unwrap_or(1.0)).round() as i32;
    let (ww, wh) = (ws.width as i32, ws.height as i32);
    let x = match corner {
        Corner::BottomLeft | Corner::TopLeft => bx + m,
        _ => bx + bw - ww - m,
    };
    let y = match corner {
        Corner::TopLeft | Corner::TopRight => by + m,
        _ => by + bh - wh - m,
    };
    let _ = w.set_position(PhysicalPosition::new(x, y));
}

/// Keep the window fully inside its monitor's work area.
pub fn clamp(app: &AppHandle) {
    let Some(w) = window(app) else { return };
    let (Some((bx, by, bw, bh)), Ok(ws), Ok(p)) = (bounds(&w), w.outer_size(), w.outer_position())
    else {
        return;
    };
    let x = p.x.min(bx + bw - ws.width as i32).max(bx);
    let y = p.y.min(by + bh - ws.height as i32).max(by);
    if (x, y) != (p.x, p.y) {
        let _ = w.set_position(PhysicalPosition::new(x, y));
    }
}

/// Initial placement: restore the saved position (clamped) or snap to the corner.
pub fn init_window(app: &AppHandle) {
    let s = state::settings(app);
    let Some(w) = window(app) else { return };
    fit_window(app);
    let _ = w.set_always_on_top(s.always_on_top);
    let _ = w.set_ignore_cursor_events(s.click_through);
    match s.pos {
        Some((x, y)) => {
            let _ = w.set_position(PhysicalPosition::new(x, y));
            clamp(app);
        }
        None => snap(app, s.corner),
    }
    let handle = app.clone();
    w.on_window_event(move |ev| {
        if let tauri::WindowEvent::Moved(p) = ev {
            let pos = (p.x, p.y);
            state::update_settings(&handle, |s| s.pos = Some(pos));
        }
    });
    apply_visibility(app, s.hidden);
}
