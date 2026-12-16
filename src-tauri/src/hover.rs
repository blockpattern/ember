//! Detects when the mouse is over the character.
//!
//! The webview does not reliably get mouse-move events while Ember is not the
//! active app (it never is: it is an overlay), so this polls the global cursor
//! position and tells the frontend when it enters or leaves the pet.

use crate::state::{self, Corner};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// Window is at least 200 wide and `size + 56` tall; the pet sits in the snapped corner.
fn pet_rect(size: f64, corner: Corner, win_w: f64, win_h: f64) -> (f64, f64, f64, f64) {
    let right = matches!(corner, Corner::BottomRight | Corner::TopRight);
    let bottom = matches!(corner, Corner::BottomRight | Corner::BottomLeft);
    let x = if right { win_w - size } else { 0.0 };
    let y = if bottom { win_h - size } else { 0.0 };
    (x, y, x + size, y + size)
}

pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || {
        let mut over = false;
        let debug = std::env::var_os("EMBER_HOVER_DEBUG").is_some();
        loop {
            std::thread::sleep(Duration::from_millis(100));
            let now = check(&app);
            if now != over {
                over = now;
                if debug {
                    eprintln!("[ember] hover -> {over}");
                }
                let _ = app.emit("hover-changed", over);
            }
        }
    });
}

fn check(app: &AppHandle) -> bool {
    let s = state::settings(app);
    if s.hidden || s.paused {
        return false;
    }
    let Some(w) = app.get_webview_window("main") else {
        return false;
    };
    let (Ok(cur), Ok(pos), Ok(sz), Ok(scale)) = (
        w.cursor_position(),
        w.outer_position(),
        w.outer_size(),
        w.scale_factor(),
    ) else {
        return false;
    };
    if std::env::var_os("EMBER_HOVER_DEBUG").is_some_and(|v| v == "2") {
        eprintln!(
            "[ember] cursor {:.0},{:.0} window {},{} {}x{} scale {scale}",
            cur.x, cur.y, pos.x, pos.y, sz.width, sz.height
        );
    }
    let lx = (cur.x - pos.x as f64) / scale;
    let ly = (cur.y - pos.y as f64) / scale;
    let (x0, y0, x1, y1) = pet_rect(
        s.size as f64,
        s.corner,
        sz.width as f64 / scale,
        sz.height as f64 / scale,
    );
    lx >= x0 && lx <= x1 && ly >= y0 && ly <= y1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pet_sits_in_its_corner() {
        // 120px pet in a 200x176 window.
        assert_eq!(
            pet_rect(120.0, Corner::BottomRight, 200.0, 176.0),
            (80.0, 56.0, 200.0, 176.0)
        );
        assert_eq!(
            pet_rect(120.0, Corner::BottomLeft, 200.0, 176.0),
            (0.0, 56.0, 120.0, 176.0)
        );
        assert_eq!(
            pet_rect(120.0, Corner::TopRight, 200.0, 176.0),
            (80.0, 0.0, 200.0, 120.0)
        );
        assert_eq!(
            pet_rect(120.0, Corner::TopLeft, 200.0, 176.0),
            (0.0, 0.0, 120.0, 120.0)
        );
    }
}
