//! Hold-to-aim: while the active profile's aim button is held, the mouse runs at the profile's
//! aim DPI; on release it goes back to the stage it was on.
//!
//! A low-level mouse hook watches the buttons system-wide (games included) and never blocks
//! clicks. The hook only queues press/release; a worker thread does the HID writes, keeping one
//! handle open so a switch is a single write.
//!
//! The DM220 loads a stage's DPI only when its current stage changes, so there a switch writes
//! the table with a different current stage: press puts the aim DPI into a stage other than the
//! one the mouse is on and selects it; release writes the real table back on the original stage.
//! The G502 HERO is simply given the new DPI.

use crate::actions::{active_profile, open_mouse};
use crate::state::AppState;
use anyhow::Result;
use dpi_switcher::mouse::Mouse;
use dpi_switcher::profiles::AimButton;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver as Rx, Sender, channel};
use std::time::Instant;
use tauri::{AppHandle, Manager};

/// Which button the hook reacts to; NO_BUTTON while the active profile has no aim DPI or the DPI
/// finder is testing.
static AIM_BUTTON: AtomicU8 = AtomicU8::new(NO_BUTTON);
const NO_BUTTON: u8 = 0;
/// True from the press being queued until the release; read by the stage listener.
pub static AIMING: AtomicBool = AtomicBool::new(false);
static EVENTS: OnceLock<Sender<bool>> = OnceLock::new();

fn button_code(button: AimButton) -> u8 {
    match button {
        AimButton::Right => 1,
        AimButton::Back => 2,
        AimButton::Forward => 3,
    }
}

pub fn start(app: &AppHandle) {
    let (tx, rx) = channel();
    if EVENTS.set(tx).is_err() {
        return;
    }
    let worker = app.clone();
    std::thread::spawn(move || run_worker(&worker, &rx));
    std::thread::spawn(hook::run);
    sync(app);
}

/// Re-reads the active profile's aim button. Called whenever profiles or the active one change.
pub fn sync(app: &AppHandle) {
    let state = app.state::<AppState>();
    let store = state.store.lock().unwrap();
    let aim = store.active.as_deref().and_then(|n| store.profiles.get(n)).and_then(|p| p.aim);
    let code = aim.filter(|_| !crate::finder::testing()).map_or(NO_BUTTON, |a| button_code(a.button));
    let old = AIM_BUTTON.swap(code, Ordering::SeqCst);
    // The held button changed or went away: its release would never be seen, so release now.
    if old != code && AIMING.load(Ordering::SeqCst) {
        queue(false);
    }
}

fn queue(pressed: bool) {
    if let Some(tx) = EVENTS.get() {
        let _ = tx.send(pressed);
    }
}

fn run_worker(app: &AppHandle, rx: &Rx<bool>) {
    let mut device: Option<Mouse> = None;
    // Stage to return to on release.
    let mut home = 1usize;
    let mut held = false;
    while let Ok(mut pressed) = rx.recv() {
        // Only the latest state matters when clicks pile up.
        while let Ok(next) = rx.try_recv() {
            pressed = next;
        }
        if pressed == held {
            continue;
        }
        let state = app.state::<AppState>();
        let Some(profile) = active_profile(&state) else {
            held = false;
            AIMING.store(false, Ordering::SeqCst);
            continue;
        };
        let stages = &profile.stages;
        let aim_dpi = if pressed {
            let Some(aim) = profile.aim else { continue };
            home = state.current_stage.lock().unwrap().map_or(1, usize::from).clamp(1, stages.len());
            Some(aim.dpi)
        } else {
            None
        };
        let result = {
            let _lock = state.device_lock.lock().unwrap();
            *state.last_own_switch.lock().unwrap() = Some(Instant::now());
            // Another mouse took over: aim with that one. A release still goes to the mouse that
            // was aiming.
            if pressed && device.as_ref().is_some_and(|m| m.model() != *state.model.lock().unwrap()) {
                device = None;
            }
            with_mouse(&state, &mut device, |mouse| match aim_dpi {
                Some(dpi) => mouse.start_aim(stages, home, dpi),
                None => mouse.end_aim(stages, home.min(stages.len())),
            })
        };
        match result {
            Ok(()) => held = pressed,
            // Mouse gone: drop the handle, reopen on the next click.
            Err(_) => device = None,
        }
        AIMING.store(held, Ordering::SeqCst);
    }
}

/// Runs `action` on the open mouse, opening it first if needed.
fn with_mouse(state: &AppState, device: &mut Option<Mouse>, action: impl FnOnce(&mut Mouse) -> Result<()>) -> Result<()> {
    if device.is_none() {
        *device = Some(open_mouse(state)?);
    }
    action(device.as_mut().expect("opened above"))
}

#[cfg(windows)]
mod hook {
    use super::{AIM_BUTTON, AIMING, NO_BUTTON, queue};
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, HC_ACTION, MSG, MSLLHOOKSTRUCT, SetWindowsHookExW, WH_MOUSE_LL, WM_RBUTTONDOWN,
        WM_RBUTTONUP, WM_XBUTTONDOWN, WM_XBUTTONUP, XBUTTON1, XBUTTON2,
    };

    /// Installs the hook and pumps messages; Windows calls the hook on this thread.
    pub fn run() {
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), module, 0);
            if hook.is_null() {
                return;
            }
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
        }
    }

    /// Must return fast (Windows drops slow hooks): it only queues the event.
    unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let wanted = AIM_BUTTON.load(Ordering::Relaxed);
        if code == HC_ACTION as i32 && wanted != NO_BUTTON {
            let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
            let xbutton = (info.mouseData >> 16) as u16;
            let event = match wparam as u32 {
                WM_RBUTTONDOWN => Some((1, true)),
                WM_RBUTTONUP => Some((1, false)),
                WM_XBUTTONDOWN | WM_XBUTTONUP => {
                    let which = if xbutton == XBUTTON1 { 2 } else if xbutton == XBUTTON2 { 3 } else { 0 };
                    Some((which, wparam as u32 == WM_XBUTTONDOWN))
                }
                _ => None,
            };
            if let Some((button, pressed)) = event
                && button == wanted
            {
                AIMING.store(pressed, Ordering::SeqCst);
                queue(pressed);
            }
        }
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }
}

#[cfg(not(windows))]
mod hook {
    pub fn run() {}
}
