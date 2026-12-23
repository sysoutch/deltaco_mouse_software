//! Desktop app: tray icon, global profile hotkeys, a profile editor window and an on-screen popup
//! when the profile switches.

// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod aim;
mod background;
mod commands;
mod finder;
mod hotkeys;
mod icon;
mod palette;
mod popup;
mod raw_mouse;
mod settings;
mod stage_events;
mod state;
mod tray;
mod window;

use dpi_switcher::model::Model;
use dpi_switcher::profiles::Store;
use settings::Settings;
use state::AppState;
use tauri::{Manager, RunEvent, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

/// Passed by the Windows autostart entry: start in the tray without opening the window.
const MINIMIZED_ARG: &str = "--minimized";

fn load_store() -> Store {
    match Store::load() {
        Ok(mut store) => {
            let hotkeys = store.fill_missing_hotkeys();
            if store.fill_missing_colors(palette::SLOTS) | hotkeys {
                let _ = store.save();
            }
            store
        }
        // Never overwrite a file we could not read; the watcher picks it up once it is fixed.
        Err(e) => {
            eprintln!("dpi-switcher: {e:#}");
            Store::default()
        }
    }
}

fn main() {
    for problem in Model::problems() {
        eprintln!("dpi-switcher: mouse file not used: {problem}");
    }
    let settings = Settings::load();
    let theme = settings.theme;
    tauri::Builder::default()
        // Must come first: a second launch just brings the running app's window forward.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| window::show_main(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![MINIMIZED_ARG])))
        .plugin(tauri_plugin_global_shortcut::Builder::new().with_handler(hotkeys::on_shortcut).build())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::new(load_store(), settings))
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::save_profile,
            commands::delete_profile,
            commands::apply_profile,
            commands::set_next_hotkey,
            commands::pause_hotkeys,
            commands::set_autostart,
            commands::set_theme,
            commands::set_show_popup,
            commands::set_profile_button,
            commands::refresh_receiver,
            commands::open_profiles_file,
            commands::preview_popup,
            commands::finder_begin,
            commands::finder_try_dpi,
            commands::finder_end,
            commands::finder_listen_for_turn,
            commands::finder_counts,
            commands::finder_pointer_acceleration,
        ])
        .setup(move |app| {
            let handle = app.handle();
            actions::start_worker(handle);
            *app.state::<AppState>().store_mtime.lock().unwrap() = actions::profiles_mtime();
            actions::refresh_receiver(handle);
            tray::create(handle)?;
            hotkeys::register_all(handle);
            window::apply_theme(handle, theme);
            if !std::env::args().any(|a| a == MINIMIZED_ARG) {
                window::show_main(handle);
            }
            // The window page may have asked for state before the mouse was read above.
            actions::notify_changed(handle);
            background::start(handle);
            stage_events::start(handle);
            aim::start(handle);
            Ok(())
        })
        .on_window_event(|win, event| {
            // Closing the editor keeps the app running in the tray.
            if let WindowEvent::CloseRequested { api, .. } = event
                && win.label() == window::MAIN
            {
                api.prevent_close();
                let _ = win.hide();
                finder::stop(win.app_handle());
                hotkeys::set_paused(win.app_handle(), false);
            }
        })
        .build(tauri::generate_context!())
        .expect("The app failed to start")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                finder::quit(app);
                // Without the app nobody handles the DPI buttons, so the mouse's own profile does.
                let _ = actions::release_mouse(app);
            }
        });
}
