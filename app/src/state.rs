//! Everything the app keeps in memory, and the snapshot sent to the settings window.

use crate::palette;
use crate::settings::Settings;
use dpi_switcher::model::Model;
use dpi_switcher::profiles::{Aim, Store};
use dpi_switcher::protocol;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::{Instant, SystemTime};

/// What a registered hotkey does.
#[derive(Debug, Clone)]
pub enum HotkeyAction {
    Apply(String),
    Next,
    /// Start or end measuring a full turn, for the DPI finder.
    MeasureTurn,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct ReceiverInfo {
    pub connected: bool,
    pub battery: Option<u8>,
    pub firmware: Option<String>,
    /// Why the last attempt to reach the receiver failed, for the settings window.
    pub error: Option<String>,
}

pub struct AppState {
    pub store: Mutex<Store>,
    pub settings: Mutex<Settings>,
    pub receiver: Mutex<ReceiverInfo>,
    /// The mouse that is plugged in, or was last; decides which DPI values the editor offers.
    pub model: Mutex<Model>,
    /// One HID conversation at a time: the poller and a hotkey must not interleave packets.
    pub device_lock: Mutex<()>,
    /// Shortcut id -> action, rebuilt whenever profiles change.
    pub hotkeys: Mutex<HashMap<u32, HotkeyAction>>,
    /// Hotkeys that could not be registered (taken by another app, unknown key), by owner.
    pub hotkey_errors: Mutex<BTreeMap<String, String>>,
    /// Set while the settings window records a new hotkey, so pressing it does not fire.
    pub hotkeys_paused: AtomicBool,
    /// Modified time of profiles.toml as last seen, to notice edits from the CLI or by hand.
    pub store_mtime: Mutex<Option<SystemTime>>,
    /// Bumped per popup so an older popup's hide timer does not close a newer one.
    pub popup_generation: AtomicU64,
    /// DPI stage the mouse is on (1-based), once known: from the DPI button or our own writes.
    pub current_stage: Mutex<Option<u8>>,
    /// When the app last switched the mouse's stage itself, to tell its echo from a button press.
    pub last_own_switch: Mutex<Option<Instant>>,
}

impl AppState {
    pub fn new(store: Store, settings: Settings) -> Self {
        Self {
            store: Mutex::new(store),
            model: Mutex::new(settings.last_mouse),
            settings: Mutex::new(settings),
            receiver: Mutex::new(ReceiverInfo::default()),
            device_lock: Mutex::new(()),
            hotkeys: Mutex::new(HashMap::new()),
            hotkey_errors: Mutex::new(BTreeMap::new()),
            hotkeys_paused: AtomicBool::new(false),
            store_mtime: Mutex::new(None),
            popup_generation: AtomicU64::new(0),
            current_stage: Mutex::new(None),
            last_own_switch: Mutex::new(None),
        }
    }
}

#[derive(Serialize, Clone)]
pub struct ProfileView {
    pub name: String,
    pub stages: Vec<u32>,
    pub hotkey: Option<String>,
    pub color: String,
    pub hotkey_error: Option<String>,
    pub aim: Option<Aim>,
}

/// What the settings window needs to know about the mouse model.
#[derive(Serialize, Clone)]
pub struct MouseView {
    pub name: &'static str,
    pub wireless: bool,
    pub stage_leds: &'static [String],
    pub profile_button_text: Option<&'static str>,
    pub dpi_text: String,
    pub stage_button_text: &'static str,
}

#[derive(Serialize, Clone)]
pub struct Snapshot {
    pub profiles: Vec<ProfileView>,
    pub active: Option<String>,
    /// Stage the mouse is on (1-based), when known.
    pub current_stage: Option<u8>,
    pub next_hotkey: Option<String>,
    pub next_hotkey_error: Option<String>,
    pub receiver: ReceiverInfo,
    pub mouse: MouseView,
    pub settings: Settings,
    pub autostart: bool,
    pub valid_dpis: Vec<u32>,
    pub max_stages: usize,
    pub profiles_path: String,
}

/// Label used for the next-profile hotkey in `hotkey_errors`.
pub const NEXT_HOTKEY_OWNER: &str = "\u{0}next";

pub fn profile_color(store: &Store, name: &str) -> [u8; 3] {
    store.profiles.get(name).and_then(|p| p.color).map_or(palette::NEUTRAL, palette::profile_color)
}

impl Snapshot {
    pub fn build(state: &AppState, autostart: bool) -> Self {
        let store = state.store.lock().unwrap().clone();
        let errors = state.hotkey_errors.lock().unwrap().clone();
        let model = *state.model.lock().unwrap();
        let profiles = store
            .names_sorted()
            .into_iter()
            .map(|name| {
                let p = &store.profiles[&name];
                ProfileView {
                    stages: p.stages.clone(),
                    hotkey: p.hotkey.clone().filter(|k| !k.is_empty()),
                    color: palette::hex(profile_color(&store, &name)),
                    hotkey_error: errors.get(&name).cloned(),
                    aim: p.aim,
                    name,
                }
            })
            .collect();
        Self {
            profiles,
            active: store.active.clone(),
            current_stage: *state.current_stage.lock().unwrap(),
            next_hotkey: store.next_hotkey.clone().filter(|k| !k.is_empty()),
            next_hotkey_error: errors.get(NEXT_HOTKEY_OWNER).cloned(),
            receiver: state.receiver.lock().unwrap().clone(),
            mouse: MouseView {
                name: model.name(),
                wireless: model.wireless(),
                stage_leds: model.stage_leds(),
                profile_button_text: model.profile_button_text(),
                dpi_text: model.dpi_text(),
                stage_button_text: model.stage_button_text(),
            },
            settings: state.settings.lock().unwrap().clone(),
            autostart,
            valid_dpis: model.valid_dpis(),
            max_stages: protocol::STAGE_COUNT,
            profiles_path: Store::path().map(|p| p.display().to_string()).unwrap_or_default(),
        }
    }
}
