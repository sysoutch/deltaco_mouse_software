//! The on-screen popup shown when a profile switches or the DPI button changes stage: a small card near the bottom of the
//! screen the mouse is on. It never takes focus and clicks pass through it.

use crate::state::AppState;
use crate::palette;
use dpi_switcher::profiles::Profile;
use serde::Serialize;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition};

pub const LABEL: &str = "popup";
const SHOW_EVENT: &str = "popup";
/// How long the popup stays, including its fade (the fade itself lives in popup.css).
const VISIBLE_FOR: Duration = Duration::from_millis(1900);
/// Gap between the popup and the bottom of the work area, in logical pixels.
const BOTTOM_MARGIN: f64 = 72.0;

#[derive(Serialize, Clone)]
pub struct Popup {
    kind: &'static str,
    title: String,
    detail: String,
    stages: Vec<u32>,
    color: String,
    /// 1-based stage to highlight, for the DPI-button popup.
    current: Option<u8>,
}

impl Popup {
    /// Profile switch. `stage` is the stage the mouse ended on, ringed in the popup.
    pub fn applied(name: &str, profile: &Profile, color: [u8; 3], stage: Option<usize>) -> Self {
        let detail = profile.hotkey.clone().filter(|k| !k.is_empty()).unwrap_or_default();
        Self {
            kind: "applied",
            title: name.into(),
            detail,
            stages: profile.stages.clone(),
            color: palette::hex(color),
            current: stage.map(|s| s as u8),
        }
    }

    /// DPI button pressed: the stage's DPI as the title, the profile's stages with it highlighted.
    pub fn stage(name: &str, profile: &Profile, stage: u8, color: [u8; 3]) -> Self {
        let Some(dpi) = profile.stages.get(stage as usize - 1) else {
            return Self::stage_unknown(stage);
        };
        Self {
            kind: "stage",
            title: format!("{dpi} DPI"),
            detail: name.into(),
            stages: profile.stages.clone(),
            color: palette::hex(color),
            current: Some(stage),
        }
    }

    /// Stage change while no profile from this app is on the mouse: only the stage is known.
    pub fn stage_unknown(stage: u8) -> Self {
        Self {
            kind: "stage",
            title: format!("Stage {stage}"),
            detail: String::new(),
            stages: vec![],
            color: palette::hex(palette::NEUTRAL),
            current: Some(stage),
        }
    }

    /// Two lines of text, for steps the user follows while another window has focus.
    pub fn message(title: &str, detail: &str) -> Self {
        Self {
            kind: "stage",
            title: title.into(),
            detail: detail.into(),
            stages: vec![],
            color: palette::hex(palette::NEUTRAL),
            current: None,
        }
    }

    pub fn error(title: &str, detail: &str) -> Self {
        Self { kind: "error", title: title.into(), detail: detail.into(), stages: vec![], color: String::new(), current: None }
    }
}

pub fn show(app: &AppHandle, popup: Popup) {
    let state = app.state::<AppState>();
    // Errors always show: a silent failure would leave the user guessing.
    if popup.kind != "error" && !state.settings.lock().unwrap().show_popup {
        return;
    }
    let Some(win) = app.get_webview_window(LABEL) else { return };
    if let Some(pos) = bottom_center(app, &win) {
        let _ = win.set_position(pos);
    }
    let _ = win.emit_to(LABEL, SHOW_EVENT, popup);
    let _ = win.show();
    let _ = win.set_ignore_cursor_events(true);

    let generation = state.popup_generation.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(VISIBLE_FOR);
        let current = app.state::<AppState>().popup_generation.load(Ordering::SeqCst);
        if current == generation
            && let Some(win) = app.get_webview_window(LABEL)
        {
            let _ = win.hide();
        }
    });
}

/// Bottom centre of the work area (screen minus taskbar) of the monitor the cursor is on.
fn bottom_center(app: &AppHandle, win: &tauri::WebviewWindow) -> Option<PhysicalPosition<i32>> {
    let cursor = app.cursor_position().ok()?;
    let monitor = app.monitor_from_point(cursor.x, cursor.y).ok().flatten().or_else(|| app.primary_monitor().ok().flatten())?;
    let area = monitor.work_area();
    let size = win.outer_size().ok()?;
    let margin = (BOTTOM_MARGIN * monitor.scale_factor()) as i32;
    let x = area.position.x + (area.size.width as i32 - size.width as i32) / 2;
    let y = area.position.y + area.size.height as i32 - size.height as i32 - margin;
    Some(PhysicalPosition::new(x, y))
}
