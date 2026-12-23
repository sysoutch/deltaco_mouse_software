//! Tray icon and its menu. The icon takes the active profile's colour; the menu lists every
//! profile with its hotkey and a check on the active one.

use crate::icon::{self, IconState};
use crate::state::{AppState, profile_color};
use crate::{actions, palette, window};
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_autostart::ManagerExt;

const TRAY_ID: &str = "dpi-switcher";
const PROFILE_PREFIX: &str = "profile:";
const ID_NEXT: &str = "next";
const ID_OPEN: &str = "open";
const ID_AUTOSTART: &str = "autostart";
const ID_QUIT: &str = "quit";

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    // Read before the builder chain: a lock taken inside it would still be held in build_menu.
    let mouse = app.state::<AppState>().model.lock().unwrap().name();
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon::render(&IconState::Profile(palette::NEUTRAL)))
        .tooltip(mouse)
        .menu(&build_menu(app)?)
        // One click opens the profile menu: switching is the common job. Double-click edits.
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } = event {
                window::show_main(tray.app_handle());
            }
        })
        .build(app)?;
    refresh(app);
    Ok(())
}

/// Rebuilds menu, icon and tooltip from the current state.
pub fn refresh(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    let state = app.state::<AppState>();
    let store = state.store.lock().unwrap().clone();
    let receiver = state.receiver.lock().unwrap().clone();
    let mouse = state.model.lock().unwrap().name();
    let color = store.active.as_deref().map_or(palette::NEUTRAL, |n| profile_color(&store, n));
    let icon_state = if receiver.connected { IconState::Profile(color) } else { IconState::Disconnected(color) };
    let _ = tray.set_icon(Some(icon::render(&icon_state)));
    let profile = store.active.as_deref().unwrap_or("no profile");
    let tooltip = match (receiver.connected, receiver.battery) {
        (true, Some(b)) => format!("{mouse} · {profile} · battery {b}%"),
        (true, None) => format!("{mouse} · {profile}"),
        (false, _) => "Mouse not found".into(),
    };
    let _ = tray.set_tooltip(Some(tooltip));
    if let Ok(menu) = build_menu(app) {
        let _ = tray.set_menu(Some(menu));
    }
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let state = app.state::<AppState>();
    let store = state.store.lock().unwrap().clone();
    let receiver = state.receiver.lock().unwrap().clone();
    let mouse = state.model.lock().unwrap().name();

    let header_text = match (receiver.connected, receiver.battery) {
        (true, Some(b)) => format!("{mouse}  ·  battery {b}%"),
        (true, None) => format!("{mouse}  ·  connected"),
        (false, _) => "Mouse not found".into(),
    };
    let header = MenuItem::with_id(app, "header", header_text, false, None::<&str>)?;
    let sep = || PredefinedMenuItem::separator(app);

    let mut profile_items = Vec::new();
    for name in store.names_sorted() {
        let profile = &store.profiles[&name];
        let active = store.active.as_deref() == Some(name.as_str());
        let id = format!("{PROFILE_PREFIX}{name}");
        let hotkey = profile.hotkey.as_deref().filter(|k| !k.is_empty());
        // The accelerator is only shown as text here; the real hotkey is registered globally.
        let item = CheckMenuItem::with_id(app, &id, &name, true, active, hotkey)
            .or_else(|_| CheckMenuItem::with_id(app, &id, &name, true, active, None::<&str>))?;
        profile_items.push(item);
    }
    let empty = MenuItem::with_id(app, "empty", "No profiles yet", false, None::<&str>)?;
    let next_key = store.next_hotkey.as_deref().filter(|k| !k.is_empty());
    let next = MenuItem::with_id(app, ID_NEXT, "Next profile", store.profiles.len() > 1, next_key)
        .or_else(|_| MenuItem::with_id(app, ID_NEXT, "Next profile", store.profiles.len() > 1, None::<&str>))?;
    let open = MenuItem::with_id(app, ID_OPEN, "Edit profiles…", true, None::<&str>)?;
    let autostart_on = app.autolaunch().is_enabled().unwrap_or(false);
    let autostart = CheckMenuItem::with_id(app, ID_AUTOSTART, "Start with Windows", true, autostart_on, None::<&str>)?;
    let quit = MenuItem::with_id(app, ID_QUIT, "Quit", true, None::<&str>)?;

    let (s1, s2, s3) = (sep()?, sep()?, sep()?);
    let mut items: Vec<&dyn IsMenuItem<Wry>> = vec![&header, &s1];
    if profile_items.is_empty() {
        items.push(&empty);
    }
    for item in &profile_items {
        items.push(item);
    }
    items.extend([&next as &dyn IsMenuItem<Wry>, &s2, &open, &autostart, &s3, &quit]);
    Menu::with_items(app, &items)
}

fn on_menu(app: &AppHandle, id: &str) {
    if let Some(name) = id.strip_prefix(PROFILE_PREFIX) {
        let name = name.to_string();
        actions::spawn(move |app| actions::apply_profile(app, &name));
        return;
    }
    match id {
        ID_NEXT => actions::spawn(actions::apply_next),
        ID_OPEN => window::show_main(app),
        ID_AUTOSTART => {
            let auto = app.autolaunch();
            let _ = if auto.is_enabled().unwrap_or(false) { auto.disable() } else { auto.enable() };
            actions::notify_changed(app);
        }
        ID_QUIT => app.exit(0),
        _ => {}
    }
}
