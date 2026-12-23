//! Commands the settings window calls. Each returns the fresh snapshot so the UI never guesses.

use crate::state::{AppState, Snapshot};
use crate::settings::Theme;
use crate::{actions, finder, hotkeys, palette, raw_mouse, window};
use dpi_switcher::profiles::{Aim, Profile};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_opener::OpenerExt;

type CmdResult = Result<Snapshot, String>;

fn ok(app: &AppHandle) -> CmdResult {
    actions::notify_changed(app);
    Ok(actions::snapshot(app))
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Empty text from the UI means "no hotkey".
fn clean_hotkey(hotkey: Option<String>) -> Result<Option<String>, String> {
    match hotkey.map(|k| k.trim().to_string()).filter(|k| !k.is_empty()) {
        Some(k) => hotkeys::parse(&k).map(|_| Some(k)),
        None => Ok(Some(String::new())),
    }
}

#[tauri::command]
pub fn get_state(app: AppHandle) -> Snapshot {
    actions::snapshot(&app)
}

#[tauri::command]
pub fn save_profile(
    app: AppHandle,
    state: State<AppState>,
    old_name: Option<String>,
    name: String,
    stages: Vec<u32>,
    hotkey: Option<String>,
    aim: Option<Aim>,
) -> CmdResult {
    let hotkey = clean_hotkey(hotkey)?;
    let was_active;
    {
        let mut store = state.store.lock().unwrap();
        let mut next = store.clone();
        let stages_changed = old_name.as_deref().and_then(|o| store.profiles.get(o)).is_none_or(|p| p.stages != stages);
        next.upsert(old_name.as_deref(), &name, Profile { hotkey, aim, ..Profile::new(stages) }).map_err(err)?;
        next.fill_missing_colors(palette::SLOTS);
        actions::save_store(&app, &next).map_err(err)?;
        was_active = stages_changed && next.active.as_deref() == Some(name.as_str());
        *store = next;
    }
    hotkeys::register_all(&app);
    // The active profile is what the mouse should have: new stages go to the mouse right away,
    // otherwise the editor would say "Active" while the mouse still runs the old ones.
    if was_active {
        actions::spawn(move |app| actions::apply_profile(app, &name));
    }
    ok(&app)
}

#[tauri::command]
pub fn delete_profile(app: AppHandle, state: State<AppState>, name: String) -> CmdResult {
    let was_active;
    {
        let mut store = state.store.lock().unwrap();
        was_active = store.active.as_deref() == Some(name.as_str());
        store.remove(&name).map_err(err)?;
        actions::save_store(&app, &store).map_err(err)?;
    }
    hotkeys::register_all(&app);
    if was_active {
        actions::spawn(actions::release_mouse);
    }
    ok(&app)
}

#[tauri::command]
pub async fn apply_profile(app: AppHandle, name: String, stage: Option<u8>) -> CmdResult {
    let worker = app.clone();
    // Without a stage the mouse stays on the one it is on.
    if stage.is_some() {
        *app.state::<AppState>().current_stage.lock().unwrap() = stage;
    }
    tauri::async_runtime::spawn_blocking(move || actions::apply_profile(&worker, &name))
        .await
        .map_err(err)?
        .map_err(|e| format!("Could not write to the mouse: {e:#}"))?;
    Ok(actions::snapshot(&app))
}

#[tauri::command]
pub fn set_next_hotkey(app: AppHandle, state: State<AppState>, hotkey: Option<String>) -> CmdResult {
    let hotkey = clean_hotkey(hotkey)?;
    {
        let mut store = state.store.lock().unwrap();
        store.set_next_hotkey(hotkey).map_err(err)?;
        actions::save_store(&app, &store).map_err(err)?;
    }
    hotkeys::register_all(&app);
    ok(&app)
}

#[tauri::command]
pub fn pause_hotkeys(app: AppHandle, paused: bool) {
    hotkeys::set_paused(&app, paused);
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> CmdResult {
    let auto = app.autolaunch();
    if enabled { auto.enable() } else { auto.disable() }.map_err(err)?;
    ok(&app)
}

#[tauri::command]
pub fn set_theme(app: AppHandle, state: State<AppState>, theme: Theme) -> CmdResult {
    let mut settings = state.settings.lock().unwrap().clone();
    settings.theme = theme;
    settings.save().map_err(err)?;
    *state.settings.lock().unwrap() = settings;
    window::apply_theme(&app, theme);
    ok(&app)
}

#[tauri::command]
pub fn set_show_popup(app: AppHandle, state: State<AppState>, show: bool) -> CmdResult {
    let mut settings = state.settings.lock().unwrap().clone();
    settings.show_popup = show;
    settings.save().map_err(err)?;
    *state.settings.lock().unwrap() = settings;
    ok(&app)
}

#[tauri::command]
pub fn set_profile_button(app: AppHandle, state: State<AppState>, enabled: bool) -> CmdResult {
    let mut settings = state.settings.lock().unwrap().clone();
    settings.profile_button = enabled;
    settings.save().map_err(err)?;
    *state.settings.lock().unwrap() = settings;
    ok(&app)
}

#[tauri::command]
pub async fn refresh_receiver(app: AppHandle) -> CmdResult {
    let worker = app.clone();
    tauri::async_runtime::spawn_blocking(move || actions::refresh_receiver(&worker)).await.map_err(err)?;
    ok(&app)
}

#[tauri::command]
pub fn open_profiles_file(app: AppHandle) -> Result<(), String> {
    let path = dpi_switcher::profiles::Store::path().map_err(err)?;
    let folder = path.parent().map(|p| p.to_path_buf()).unwrap_or(path.clone());
    app.opener().reveal_item_in_dir(&path).or_else(|_| app.opener().open_path(folder.display().to_string(), None::<&str>)).map_err(err)
}

/// Lets the settings window show what the popup looks like.
#[tauri::command]
pub fn preview_popup(app: AppHandle, state: State<AppState>, name: String) -> Result<(), String> {
    let store = state.store.lock().unwrap().clone();
    let profile = store.get(&name).map_err(err)?.clone();
    let color = crate::state::profile_color(&store, &name);
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || crate::popup::show(&app2, crate::popup::Popup::applied(&name, &profile, color, None)));
    Ok(())
}

#[tauri::command]
pub fn finder_begin(app: AppHandle) {
    finder::begin(&app);
}

#[tauri::command]
pub async fn finder_try_dpi(app: AppHandle, dpi: u32) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || finder::try_dpi(&app, dpi))
        .await
        .map_err(err)?
        .map_err(|e| format!("Could not change the DPI: {e:#}"))
}

#[tauri::command]
pub fn finder_end(app: AppHandle) {
    finder::end(&app);
}

#[tauri::command]
pub fn finder_listen_for_turn(app: AppHandle, on: bool) -> Result<(), String> {
    finder::listen_for_turn(&app, on).map_err(err)
}

/// Movement the sensor reported since the tests began, if this system can count it.
#[tauri::command]
pub fn finder_counts() -> Option<raw_mouse::Counts> {
    raw_mouse::read()
}

#[tauri::command]
pub fn finder_pointer_acceleration() -> bool {
    finder::pointer_acceleration()
}
