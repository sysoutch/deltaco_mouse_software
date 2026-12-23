//! Settings that only the desktop app uses, kept apart from the shared profiles file.

use anyhow::{Context, Result};
use dpi_switcher::model::Model;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const FILE_NAME: &str = "app.toml";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub theme: Theme,
    /// Show the on-screen popup when a profile is switched.
    #[serde(default = "yes")]
    pub show_popup: bool,
    /// The mouse's profile button switches to the next profile.
    #[serde(default = "yes")]
    pub profile_button: bool,
    /// The mouse used last, so the editor offers its DPI values while no mouse is plugged in.
    #[serde(default)]
    pub last_mouse: Model,
}

fn yes() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self { theme: Theme::System, show_popup: true, profile_button: true, last_mouse: Model::default() }
    }
}

impl Settings {
    fn path() -> Result<PathBuf> {
        let profiles = dpi_switcher::profiles::Store::path()?;
        Ok(profiles.with_file_name(FILE_NAME))
    }

    pub fn load() -> Self {
        Self::path()
            .ok()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::path()?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, toml::to_string_pretty(self)?).with_context(|| format!("Writing {}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_settings_files_get_the_profile_button() {
        let settings: Settings = toml::from_str("theme = \"dark\"\nshow_popup = false").unwrap();
        assert!(settings.profile_button && !settings.show_popup);
        assert_eq!(settings.last_mouse, Model::default());
    }

    #[test]
    fn the_last_mouse_is_remembered() {
        let g502 = Model::by_id("g502-hero").unwrap();
        let saved = toml::to_string_pretty(&Settings { last_mouse: g502, ..Settings::default() }).unwrap();
        assert_eq!(toml::from_str::<Settings>(&saved).unwrap().last_mouse, g502);
    }
}
