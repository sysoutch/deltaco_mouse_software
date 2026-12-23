//! Follows the mouse's DPI and profile buttons. Some mice (DM220) switch stage themselves and
//! report it; on others (G502 HERO) the app does the switching. Each change updates the current stage and shows the
//! stage popup.

use crate::actions;
use crate::popup::{self, Popup};
use crate::state::{AppState, profile_color};
use dpi_switcher::model::Model;
use dpi_switcher::mouse::{MouseEvents, StageEvent, step_stage};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// How long one read waits before checking the channel is still there.
const READ_TIMEOUT: Duration = Duration::from_millis(1000);
/// How long to wait before reopening the channel after the receiver went away.
const REOPEN_DELAY: Duration = Duration::from_secs(3);
/// Stage reports right after the app itself switched stages belong to that switch; its own popup
/// already showed them.
pub const OWN_SWITCH_QUIET: Duration = Duration::from_millis(800);

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            // No mouse yet, or it was unplugged: try again after a pause.
            if let Ok(mut events) = open(&app) {
                // A mouse that was just plugged in may need the active profile again.
                if actions::refresh_receiver(&app) {
                    actions::notify_changed(&app);
                }
                // Ends when another mouse takes over too, to listen to that one instead.
                while events.model() == model_in_use(&app)
                    && let Ok(next) = events.next(READ_TIMEOUT)
                {
                    match next {
                        Some(StageEvent::Switched(stage)) => on_stage(&app, stage),
                        Some(StageEvent::Step(step)) => on_step(&app, step),
                        Some(StageEvent::NextProfile) => on_profile_button(&app),
                        None => {}
                    }
                }
            }
            std::thread::sleep(REOPEN_DELAY);
        }
    });
}

fn model_in_use(app: &AppHandle) -> Model {
    *app.state::<AppState>().model.lock().unwrap()
}

fn open(app: &AppHandle) -> anyhow::Result<MouseEvents> {
    let state = app.state::<AppState>();
    let _device = state.device_lock.lock().unwrap();
    MouseEvents::open()
}

/// A DPI button on a mouse that leaves the switching to the app.
fn on_step(app: &AppHandle, step: i8) {
    if crate::aim::AIMING.load(std::sync::atomic::Ordering::SeqCst) || crate::finder::testing() {
        return;
    }
    let state = app.state::<AppState>();
    let Some(profile) = actions::active_profile(&state) else { return };
    let current = state.current_stage.lock().unwrap().map_or(1, usize::from);
    let stage = step_stage(current, step, profile.stages.len());
    let written = {
        let _device = state.device_lock.lock().unwrap();
        actions::open_mouse(&state).and_then(|mut m| m.set_dpi_stages(&profile.stages, stage))
    };
    if let Ok(stage) = written {
        show_stage(app, stage as u8);
    }
}

fn on_profile_button(app: &AppHandle) {
    if crate::aim::AIMING.load(std::sync::atomic::Ordering::SeqCst) || crate::finder::testing() {
        return;
    }
    if app.state::<AppState>().settings.lock().unwrap().profile_button {
        actions::spawn(actions::apply_next);
    }
}

fn on_stage(app: &AppHandle, stage: u8) {
    // While aiming the mouse sits on a borrowed stage; the stage to return to must not change.
    if crate::aim::AIMING.load(std::sync::atomic::Ordering::SeqCst) || crate::finder::testing() {
        return;
    }
    let state = app.state::<AppState>();
    if state.last_own_switch.lock().unwrap().is_some_and(|t| t.elapsed() < OWN_SWITCH_QUIET) {
        *state.current_stage.lock().unwrap() = Some(stage);
        actions::notify_changed(app);
        return;
    }
    show_stage(app, stage);
}

fn show_stage(app: &AppHandle, stage: u8) {
    let state = app.state::<AppState>();
    *state.current_stage.lock().unwrap() = Some(stage);
    actions::notify_changed(app);
    let store = state.store.lock().unwrap().clone();
    let active = store.active.as_deref().and_then(|name| store.profiles.get(name).map(|p| (name, p)));
    let popup = match active {
        Some((name, profile)) => Popup::stage(name, profile, stage, profile_color(&store, name)),
        None => Popup::stage_unknown(stage),
    };
    popup::show(app, popup);
}

/// Called after the app wrote a table that left the mouse on `stage`.
pub fn note_own_switch(app: &AppHandle, stage: usize) {
    let state = app.state::<AppState>();
    *state.last_own_switch.lock().unwrap() = Some(Instant::now());
    *state.current_stage.lock().unwrap() = Some(stage as u8);
}
