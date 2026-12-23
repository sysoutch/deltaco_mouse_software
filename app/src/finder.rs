//! The part of the DPI finder that needs the PC: trying DPI values on the mouse without saving
//! them, and measuring how far the mouse moves for one full turn in a game. The tests themselves
//! run in the settings window (`ui/src/finder`).

use crate::popup::{self, Popup};
use crate::state::{AppState, HotkeyAction};
use crate::{actions, aim, hotkeys, raw_mouse, window};
use anyhow::{Result, bail};
use serde::Serialize;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager};

/// Starts and ends the measurement of a full turn. A plain key, so it can be pressed in a game.
pub const TURN_KEY: &str = "F8";
const TURN_EVENT: &str = "turn";
/// Tells the settings window that the app ended a test or a measurement itself.
const STOPPED_EVENT: &str = "finder-stopped";
/// Less movement than this between the two presses is a mistake, not a full turn.
const MIN_TURN_COUNTS: u64 = 200;

/// True while the finder decides the DPI: profiles, DPI buttons and hold to aim wait.
static TESTING: AtomicBool = AtomicBool::new(false);

/// Where the measurement of a turn is. `Counting` holds the counter's value at the first press.
#[derive(Clone, Copy, PartialEq)]
enum Turn {
    Off,
    Ready,
    Counting(i64),
}

static TURN: Mutex<Turn> = Mutex::new(Turn::Off);

/// What the settings window hears about a measurement.
#[derive(Serialize, Clone)]
#[serde(tag = "state", rename_all = "lowercase")]
enum TurnUpdate {
    Started,
    Done { counts: u64 },
    Failed,
}

pub fn testing() -> bool {
    TESTING.load(Ordering::SeqCst)
}

/// Takes over the DPI and makes the settings window full screen.
pub fn begin(app: &AppHandle) {
    if TESTING.swap(true, Ordering::SeqCst) {
        return;
    }
    hotkeys::set_paused(app, true);
    aim::sync(app);
    raw_mouse::set_running(true);
    if let Some(win) = app.get_webview_window(window::MAIN) {
        let _ = win.set_fullscreen(true);
    }
}

/// Puts `dpi` on the mouse without saving it anywhere. Refused once the test has ended, because
/// nothing would undo it.
pub fn try_dpi(app: &AppHandle, dpi: u32) -> Result<()> {
    let state = app.state::<AppState>();
    // Checked under the lock: `end` clears the flag first, so its undo always comes after this.
    let _device = state.device_lock.lock().unwrap();
    if !testing() {
        bail!("The test has ended.");
    }
    let mut mouse = actions::open_mouse(&state)?;
    // Without this the G502's DPI buttons would switch to a stage from its own memory.
    mouse.take_over()?;
    mouse.set_dpi_stages(&[dpi], 1)?;
    Ok(())
}

/// Gives the mouse back what it had before `begin`.
pub fn end(app: &AppHandle) {
    if !TESTING.swap(false, Ordering::SeqCst) {
        return;
    }
    raw_mouse::set_running(false);
    hotkeys::set_paused(app, false);
    aim::sync(app);
    if let Some(win) = app.get_webview_window(window::MAIN) {
        let _ = win.set_fullscreen(false);
    }
    actions::spawn(actions::undo_temporary_dpi);
}

/// The window was closed: ends whatever the finder was doing and tells its page.
pub fn stop(app: &AppHandle) {
    end(app);
    if listening_for_turn() {
        let _ = listen_for_turn(app, false);
    }
    let _ = app.emit_to(window::MAIN, STOPPED_EVENT, ());
}

/// The app is quitting: undoes a test speed right away, as there is no later.
pub fn quit(app: &AppHandle) {
    if TESTING.swap(false, Ordering::SeqCst) {
        let _ = actions::undo_temporary_dpi(app);
    }
}

/// Turns the key for measuring a full turn on or off.
pub fn listen_for_turn(app: &AppHandle, on: bool) -> Result<()> {
    *TURN.lock().unwrap() = if on { Turn::Ready } else { Turn::Off };
    raw_mouse::set_running(on || testing());
    hotkeys::register_all(app);
    let taken = !app.state::<AppState>().hotkeys.lock().unwrap().values().any(|a| matches!(a, HotkeyAction::MeasureTurn));
    if on && taken {
        *TURN.lock().unwrap() = Turn::Off;
        raw_mouse::set_running(testing());
        bail!("{TURN_KEY} is taken by another app.");
    }
    Ok(())
}

pub fn listening_for_turn() -> bool {
    *TURN.lock().unwrap() != Turn::Off
}

/// `TURN_KEY` was pressed: the first press starts a measurement, the second ends it.
pub fn on_turn_key(app: &AppHandle) {
    let Some((x, _)) = raw_mouse::read() else {
        let _ = app.emit_to(window::MAIN, TURN_EVENT, TurnUpdate::Failed);
        return;
    };
    let (next, update) = {
        let mut turn = TURN.lock().unwrap();
        let (next, update) = step(*turn, x);
        *turn = next;
        (next, update)
    };
    let Some(update) = update else { return };
    let popup = match (&update, next) {
        (_, Turn::Counting(_)) => Popup::message("Turn around once", &format!("Then press {TURN_KEY} again")),
        (TurnUpdate::Failed, _) => Popup::message("Not a full turn", &format!("Press {TURN_KEY} to try again")),
        _ => Popup::message("Turn measured", "Go back to the app"),
    };
    let _ = app.emit_to(window::MAIN, TURN_EVENT, update);
    popup::show(app, popup);
}

fn step(turn: Turn, x: i64) -> (Turn, Option<TurnUpdate>) {
    match turn {
        Turn::Off => (Turn::Off, None),
        Turn::Ready => (Turn::Counting(x), Some(TurnUpdate::Started)),
        Turn::Counting(start) => match x.abs_diff(start) {
            counts if counts < MIN_TURN_COUNTS => (Turn::Ready, Some(TurnUpdate::Failed)),
            counts => (Turn::Ready, Some(TurnUpdate::Done { counts })),
        },
    }
}

/// True if Windows' "Enhance pointer precision" (mouse acceleration) is on.
#[cfg(windows)]
pub fn pointer_acceleration() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETMOUSE, SystemParametersInfoW};
    // Two thresholds, then the acceleration level.
    let mut mouse = [0i32; 3];
    let ok = unsafe { SystemParametersInfoW(SPI_GETMOUSE, 0, mouse.as_mut_ptr().cast(), 0) };
    ok != 0 && mouse[2] != 0
}

#[cfg(not(windows))]
pub fn pointer_acceleration() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_takes_two_presses() {
        let (turn, _) = step(Turn::Ready, 500);
        assert!(turn == Turn::Counting(500));
        // Turning left counts down.
        let (turn, update) = step(turn, -7500);
        assert!(turn == Turn::Ready);
        assert!(matches!(update, Some(TurnUpdate::Done { counts: 8000 })));
        assert!(matches!(step(Turn::Counting(0), 20).1, Some(TurnUpdate::Failed)));
        assert!(step(Turn::Off, 0).1.is_none());
    }
}
