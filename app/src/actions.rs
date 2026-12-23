//! Things the tray, the hotkeys and the settings window all trigger: writing a profile to the
//! mouse, reading the receiver, saving profiles and telling every view that something changed.

use crate::popup::{self, Popup};
use crate::state::{AppState, ReceiverInfo, Snapshot, profile_color};
use crate::{hotkeys, tray};
use anyhow::{Result, anyhow};
use dpi_switcher::mouse::{Mouse, MouseStatus};
use dpi_switcher::profiles::{Profile, Store};
use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::time::Instant;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_autostart::ManagerExt;

/// Event the settings window listens to for a fresh snapshot.
pub const STATE_EVENT: &str = "state";

pub fn snapshot(app: &AppHandle) -> Snapshot {
    let autostart = app.autolaunch().is_enabled().unwrap_or(false);
    Snapshot::build(&app.state::<AppState>(), autostart)
}

/// Pushes the new state to the tray and the settings window.
pub fn notify_changed(app: &AppHandle) {
    crate::aim::sync(app);
    tray::refresh(app);
    let _ = app.emit_to("main", STATE_EVENT, snapshot(app));
}

/// Saves profiles and remembers the file time, so the watcher does not reload our own write.
pub fn save_store(app: &AppHandle, store: &Store) -> Result<()> {
    store.save()?;
    let state = app.state::<AppState>();
    *state.store_mtime.lock().unwrap() = profiles_mtime();
    Ok(())
}

pub fn profiles_mtime() -> Option<std::time::SystemTime> {
    Store::path().ok().and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok())
}

/// Opens the mouse and remembers which model it is, so everything else follows when another one
/// is plugged in. Use this instead of `Mouse::open`, with `device_lock` held.
pub fn open_mouse(state: &AppState) -> Result<Mouse> {
    let mouse = Mouse::open()?;
    let model = mouse.model();
    *state.model.lock().unwrap() = model;
    let mut settings = state.settings.lock().unwrap();
    if settings.last_mouse != model {
        settings.last_mouse = model;
        // Only a convenience for the next start; the mouse works without it.
        if let Err(e) = settings.save() {
            eprintln!("dpi-switcher: {e:#}");
        }
    }
    Ok(mouse)
}

/// Writes a saved profile to the mouse, marks it active and shows the popup.
pub fn apply_profile(app: &AppHandle, name: &str) -> Result<()> {
    let state = app.state::<AppState>();
    let profile = state.store.lock().unwrap().get(name)?.clone();
    let result = {
        let _device = state.device_lock.lock().unwrap();
        let known = *state.current_stage.lock().unwrap();
        open_mouse(&state).and_then(|mut m| {
            m.model().check(&profile)?;
            // Stay on the stage the mouse is on: the one we tracked, else what the mouse reports.
            let stage = known.map(usize::from).or_else(|| m.status().ok().and_then(|s| s.stage).map(usize::from));
            m.take_over()?;
            m.set_dpi_stages(&profile.stages, stage.unwrap_or(1))
        })
    };
    match result {
        Ok(stage) => {
            crate::stage_events::note_own_switch(app, stage);
            let color = {
                let mut store = state.store.lock().unwrap();
                store.active = Some(name.to_string());
                save_store(app, &store)?;
                profile_color(&store, name)
            };
            set_receiver(app, |r| r.connected = true);
            notify_changed(app);
            popup::show(app, Popup::applied(name, &profile, color, Some(stage)));
            Ok(())
        }
        Err(e) => {
            // Finds out whether the mouse is gone or refused the profile.
            refresh_receiver(app);
            notify_changed(app);
            let connected = state.receiver.lock().unwrap().connected;
            let detail = if connected { format!("{e:#}") } else { "Is the mouse plugged in?".into() };
            popup::show(app, Popup::error("Could not switch profile", &detail));
            Err(e)
        }
    }
}

pub fn apply_next(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    let model = *state.model.lock().unwrap();
    let store = state.store.lock().unwrap().clone();
    if store.profiles.is_empty() {
        return Err(anyhow!("No profiles yet."));
    }
    let Some(name) = store.next_name(model) else {
        let reason = format!("No profile fits the {}.", model.name());
        popup::show(app, Popup::error("Could not switch profile", &reason));
        return Err(anyhow!(reason));
    };
    apply_profile(app, &name)
}

fn set_receiver(app: &AppHandle, change: impl FnOnce(&mut ReceiverInfo)) {
    change(&mut app.state::<AppState>().receiver.lock().unwrap());
}

/// Looks for the mouse and reads battery and firmware. A mouse that was plugged in again (or
/// lost its settings some other way) gets the active profile back. Returns true if anything the
/// user sees changed.
pub fn refresh_receiver(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let old_model = *state.model.lock().unwrap();
    let info = {
        let _device = state.device_lock.lock().unwrap();
        match open_mouse(&state).and_then(|mut m| read_mouse(&state, &mut m)) {
            Ok(s) => ReceiverInfo { connected: true, battery: s.battery_percent, firmware: s.firmware, error: None },
            Err(e) => ReceiverInfo { error: Some(format!("{e:#}")), ..ReceiverInfo::default() },
        }
    };
    let mut current = state.receiver.lock().unwrap();
    let changed = *current != info || *state.model.lock().unwrap() != old_model;
    *current = info;
    changed
}

fn read_mouse(state: &AppState, mouse: &mut Mouse) -> Result<MouseStatus> {
    if mouse.needs_take_over()? {
        restore_profile(state, mouse)?;
    }
    mouse.status()
}

/// Puts the active profile, if there is one, back on a mouse that forgot it.
fn restore_profile(state: &AppState, mouse: &mut Mouse) -> Result<()> {
    let Some(profile) = active_profile(state).filter(|p| mouse.model().check(p).is_ok()) else {
        return Ok(());
    };
    let known = *state.current_stage.lock().unwrap();
    mouse.take_over()?;
    // The DM220 reports this switch like a press of its DPI button. Marked before and after the
    // write, as a report can arrive while it is still going on.
    *state.last_own_switch.lock().unwrap() = Some(Instant::now());
    let stage = mouse.set_dpi_stages(&profile.stages, known.map_or(1, usize::from))?;
    *state.last_own_switch.lock().unwrap() = Some(Instant::now());
    *state.current_stage.lock().unwrap() = Some(stage as u8);
    Ok(())
}

pub fn active_profile(state: &AppState) -> Option<Profile> {
    let store = state.store.lock().unwrap();
    store.active.as_deref().and_then(|n| store.profiles.get(n)).cloned()
}

/// Gives the mouse back to its own memory: on quit, or when the profile on it was deleted.
pub fn release_mouse(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    let _device = state.device_lock.lock().unwrap();
    open_mouse(&state)?.release()
}

/// After the DPI finder tried values on the mouse: back to the active profile, or to the mouse's
/// own memory if there is none.
pub fn undo_temporary_dpi(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    if active_profile(&state).is_none() {
        return release_mouse(app);
    }
    let _device = state.device_lock.lock().unwrap();
    restore_profile(&state, &mut open_mouse(&state)?)
}

/// Re-reads profiles.toml after an outside edit (CLI, text editor).
pub fn reload_store(app: &AppHandle) -> Result<()> {
    let mut store = Store::load()?;
    // Profiles added by the CLI get their colour here.
    if store.fill_missing_colors(crate::palette::SLOTS) {
        save_store(app, &store)?;
    }
    let state = app.state::<AppState>();
    let before = active_profile(&state);
    *state.store.lock().unwrap() = store;
    *state.store_mtime.lock().unwrap() = profiles_mtime();
    hotkeys::register_all(app);
    notify_changed(app);
    let after = active_profile(&state);
    if after.is_some() && after != before {
        spawn(sync_stage);
    }
    Ok(())
}

/// After an outside edit of the active profile: a mouse that only knows one DPI at a time gets
/// the one for the stage it is on. One that stores the stages got them from whoever made the edit.
fn sync_stage(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    let _device = state.device_lock.lock().unwrap();
    let mut mouse = open_mouse(&state)?;
    if !mouse.stores_stages() {
        restore_profile(&state, &mut mouse)?;
    }
    Ok(())
}

type Job = Box<dyn FnOnce(&AppHandle) -> Result<()> + Send>;
static JOBS: OnceLock<Sender<Job>> = OnceLock::new();

/// Starts the one worker that runs device jobs. One worker keeps hotkey presses in order:
/// pressing 1 then 2 quickly always ends on 2.
pub fn start_worker(app: &AppHandle) {
    let (tx, rx) = channel::<Job>();
    let app = app.clone();
    std::thread::spawn(move || {
        for job in rx {
            if let Err(e) = job(&app) {
                eprintln!("dpi-switcher: {e:#}");
            }
        }
    });
    let _ = JOBS.set(tx);
}

/// Queues an action off the UI thread; HID writes take a few milliseconds and must not stall it.
pub fn spawn(job: impl FnOnce(&AppHandle) -> Result<()> + Send + 'static) {
    if let Some(tx) = JOBS.get() {
        let _ = tx.send(Box::new(job));
    }
}
