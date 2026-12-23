//! Named DPI profiles, saved as TOML in the user's config folder
//! (`%APPDATA%\dm220\profiles.toml` on Windows). Shared by the CLI and the desktop app, so a
//! profile saved in one shows up in the other.

use crate::model::Model;
use crate::protocol;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

const APP_DIR: &str = "dm220";
const FILE_NAME: &str = "profiles.toml";
/// Environment variable that moves the profiles (and the app's settings next to them).
const CONFIG_DIR_ENV: &str = "DM220_CONFIG_DIR";
/// Hotkeys handed out to profiles that have none: Ctrl+Alt+1 ... Ctrl+Alt+9.
const AUTO_HOTKEY_PREFIX: &str = "Ctrl+Alt+";
const AUTO_HOTKEY_SLOTS: u32 = 9;
const DEFAULT_NEXT_HOTKEY: &str = "Ctrl+Alt+0";
pub const MAX_NAME_LEN: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Store {
    /// Name of the profile last written to the mouse.
    #[serde(default)]
    pub active: Option<String>,
    /// Hotkey that cycles to the next profile. `None` = no hotkey.
    #[serde(default = "default_next_hotkey")]
    pub next_hotkey: Option<String>,
    #[serde(default)]
    pub profiles: BTreeMap<String, Profile>,
}

fn default_next_hotkey() -> Option<String> {
    Some(DEFAULT_NEXT_HOTKEY.into())
}

impl Default for Store {
    fn default() -> Self {
        Self { active: None, next_hotkey: default_next_hotkey(), profiles: BTreeMap::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// DPI per stage, in the order the DPI button cycles through them (1 to 5 stages).
    pub stages: Vec<u32>,
    /// Global hotkey that applies this profile, e.g. "Ctrl+Alt+1".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hotkey: Option<String>,
    /// Colour slot in the desktop app's palette, fixed once given so a profile keeps its colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<usize>,
    /// Temporary DPI while a mouse button is held (aiming in shooters). Used by the desktop app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aim: Option<Aim>,
}

/// Hold-to-aim: while `button` is held the mouse runs at `dpi`, and goes back on release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Aim {
    pub dpi: u32,
    #[serde(default)]
    pub button: AimButton,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AimButton {
    /// Right mouse button (aim down sights in most shooters).
    #[default]
    Right,
    /// Rear side button (Windows calls it X1 / "back").
    Back,
    /// Front side button (X2 / "forward").
    Forward,
}

impl std::str::FromStr for AimButton {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "right" => Ok(Self::Right),
            "back" => Ok(Self::Back),
            "forward" => Ok(Self::Forward),
            _ => Err(format!("Unknown button '{s}'. Use right, back or forward.")),
        }
    }
}

impl Profile {
    pub fn new(stages: Vec<u32>) -> Self {
        Self { stages, hotkey: None, color: None, aim: None }
    }

    /// Every DPI in the profile: the stages, then the aim DPI.
    pub fn dpis(&self) -> impl Iterator<Item = u32> {
        self.stages.iter().copied().chain(self.aim.map(|a| a.dpi))
    }

    /// Checks the profile before it is saved. A DPI is fine if any supported mouse has it;
    /// `Model::check` checks for the mouse that is plugged in.
    pub fn validate(&self) -> Result<()> {
        if self.stages.is_empty() || self.stages.len() > protocol::STAGE_COUNT {
            bail!("A profile needs 1 to {} stages.", protocol::STAGE_COUNT);
        }
        if let Some(dpi) = self.dpis().find(|dpi| !Model::all().iter().any(|m| m.supports_dpi(*dpi))) {
            let ranges: Vec<String> = Model::all().iter().map(|m| format!("{}: {}", m.name(), m.dpi_text())).collect();
            bail!("{dpi} DPI is not possible. {}.", ranges.join(". "));
        }
        Ok(())
    }
}

pub fn validate_name(name: &str) -> Result<()> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        bail!("Give the profile a name.");
    }
    if trimmed.chars().count() > MAX_NAME_LEN {
        bail!("Keep the name to {MAX_NAME_LEN} characters or fewer.");
    }
    Ok(())
}

impl Store {
    /// `%APPDATA%\dm220\profiles.toml`, or `profiles.toml` in `DM220_CONFIG_DIR` when that is set
    /// (a portable setup, or a separate set of profiles for testing).
    pub fn path() -> Result<PathBuf> {
        if let Some(dir) = std::env::var_os(CONFIG_DIR_ENV).filter(|d| !d.is_empty()) {
            return Ok(PathBuf::from(dir).join(FILE_NAME));
        }
        let base = dirs::config_dir().context("No config folder found")?;
        Ok(base.join(APP_DIR).join(FILE_NAME))
    }

    pub fn load() -> Result<Self> {
        let path = Self::path()?;
        if !path.exists() {
            return Ok(Self::with_defaults());
        }
        let text = std::fs::read_to_string(&path).with_context(|| format!("Reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("{} is not valid", path.display()))
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::path()?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, toml::to_string_pretty(self)?)
            .with_context(|| format!("Writing {}", path.display()))
    }

    /// Starter profiles so the tools work right away.
    fn with_defaults() -> Self {
        let mut s = Self::default();
        // Deltaco's factory stages, per the DM220 manual.
        s.profiles.insert("factory".into(), Profile::new(vec![400, 800, 1600, 2400, 4800]));
        // The stages this mouse had before the tool existed.
        s.profiles.insert("original".into(), Profile::new(vec![300, 400, 500, 700, 800]));
        s.fill_missing_hotkeys();
        s
    }

    pub fn get(&self, name: &str) -> Result<&Profile> {
        match self.profiles.get(name) {
            Some(p) => Ok(p),
            None => bail!("No profile named '{name}'."),
        }
    }

    /// Profile names in display order: alphabetical, ignoring case.
    pub fn names_sorted(&self) -> Vec<String> {
        let mut names: Vec<String> = self.profiles.keys().cloned().collect();
        names.sort_by_key(|n| (n.to_lowercase(), n.clone()));
        names
    }

    /// Gives every profile without a colour the least used of `slots` palette colours.
    /// Returns true if anything changed.
    pub fn fill_missing_colors(&mut self, slots: usize) -> bool {
        let mut changed = false;
        for name in self.names_sorted() {
            if self.profiles[&name].color.is_some_and(|c| c < slots) {
                continue;
            }
            let mut uses = vec![0usize; slots];
            for c in self.profiles.values().filter_map(|p| p.color).filter(|c| *c < slots) {
                uses[c] += 1;
            }
            let least = (0..slots).min_by_key(|&i| (uses[i], i)).unwrap_or(0);
            self.profiles.get_mut(&name).unwrap().color = Some(least);
            changed = true;
        }
        changed
    }

    /// Every hotkey in use, normalised for comparison.
    fn used_hotkeys(&self) -> Vec<String> {
        self.profiles
            .values()
            .filter_map(|p| p.hotkey.as_deref())
            .chain(self.next_hotkey.as_deref())
            .map(normalise_hotkey)
            .collect()
    }

    /// Gives every profile without a hotkey the first free Ctrl+Alt+<digit>. Returns true if
    /// anything changed. Profiles whose hotkey was cleared on purpose (empty string) are skipped.
    pub fn fill_missing_hotkeys(&mut self) -> bool {
        let mut used = self.used_hotkeys();
        let mut changed = false;
        let names = self.names_sorted();
        for name in names {
            if self.profiles[&name].hotkey.is_some() {
                continue;
            }
            let free = (1..=AUTO_HOTKEY_SLOTS)
                .map(|n| format!("{AUTO_HOTKEY_PREFIX}{n}"))
                .find(|k| !used.contains(&normalise_hotkey(k)));
            if let Some(key) = free {
                used.push(normalise_hotkey(&key));
                self.profiles.get_mut(&name).unwrap().hotkey = Some(key);
                changed = true;
            }
        }
        changed
    }

    /// Returns the name of another profile (or "next profile") that already uses `hotkey`.
    pub fn hotkey_owner(&self, hotkey: &str, except_profile: Option<&str>) -> Option<String> {
        let wanted = normalise_hotkey(hotkey);
        if self.next_hotkey.as_deref().map(normalise_hotkey).as_deref() == Some(wanted.as_str()) {
            return Some("Next profile".into());
        }
        self.profiles
            .iter()
            .filter(|(n, _)| Some(n.as_str()) != except_profile)
            .find(|(_, p)| p.hotkey.as_deref().map(normalise_hotkey).as_deref() == Some(wanted.as_str()))
            .map(|(n, _)| n.clone())
    }

    /// Inserts or replaces a profile; `old_name` renames it and keeps it active if it was.
    pub fn upsert(&mut self, old_name: Option<&str>, name: &str, profile: Profile) -> Result<()> {
        validate_name(name)?;
        profile.validate()?;
        let name = name.trim().to_string();
        let renaming = old_name.is_some_and(|o| o != name);
        if (renaming || old_name.is_none()) && self.profiles.contains_key(&name) {
            bail!("A profile named '{name}' already exists.");
        }
        if let Some(key) = profile.hotkey.as_deref().filter(|k| !k.is_empty())
            && let Some(owner) = self.hotkey_owner(key, old_name)
        {
            bail!("{key} is already used by '{owner}'.");
        }
        let mut profile = profile;
        if profile.color.is_none() {
            profile.color = old_name.and_then(|o| self.profiles.get(o)).and_then(|p| p.color);
        }
        if let Some(old) = old_name.filter(|_| renaming) {
            self.profiles.remove(old);
            if self.active.as_deref() == Some(old) {
                self.active = Some(name.clone());
            }
        }
        self.profiles.insert(name, profile);
        Ok(())
    }

    /// Sets the next-profile hotkey; `Some("")` means cleared on purpose.
    pub fn set_next_hotkey(&mut self, hotkey: Option<String>) -> Result<()> {
        if let Some(key) = hotkey.as_deref().filter(|k| !k.is_empty()) {
            let wanted = normalise_hotkey(key);
            if let Some((owner, _)) = self
                .profiles
                .iter()
                .find(|(_, p)| p.hotkey.as_deref().map(normalise_hotkey).as_deref() == Some(wanted.as_str()))
            {
                bail!("{key} is already used by '{owner}'.");
            }
        }
        self.next_hotkey = hotkey;
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> Result<()> {
        if self.profiles.remove(name).is_none() {
            bail!("No profile named '{name}'.");
        }
        if self.active.as_deref() == Some(name) {
            self.active = None;
        }
        Ok(())
    }

    /// The profile after the active one, alphabetically, wrapping around. Skips profiles `model`
    /// cannot use: one that is always refused would never become active, so stepping would end there.
    pub fn next_name(&self, model: Model) -> Option<String> {
        let names = self.names_sorted();
        let current = self.active.as_ref().and_then(|a| names.iter().position(|n| n == a));
        let first = current.map_or(0, |i| i + 1);
        let in_order = names.iter().cycle().skip(first).take(names.len());
        in_order.into_iter().find(|name| model.check(&self.profiles[*name]).is_ok()).cloned()
    }
}

/// "ctrl + ALT+1" and "Ctrl+Alt+1" are the same hotkey.
pub fn normalise_hotkey(hotkey: &str) -> String {
    let mut parts: Vec<String> = hotkey
        .split('+')
        .map(|p| p.trim().to_ascii_uppercase())
        .map(|p| match p.as_str() {
            "CONTROL" => "CTRL".into(),
            "OPTION" => "ALT".into(),
            _ => p,
        })
        .filter(|p| !p.is_empty())
        .collect();
    let key = parts.pop().unwrap_or_default();
    parts.sort();
    parts.push(key);
    parts.join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_hotkeys_get_free_slots() {
        let mut s = Store::default();
        s.profiles.insert("a".into(), Profile { hotkey: Some("ctrl+alt+1".into()), ..Profile::new(vec![400]) });
        s.profiles.insert("b".into(), Profile::new(vec![800]));
        s.profiles.insert("c".into(), Profile { hotkey: Some(String::new()), ..Profile::new(vec![800]) });
        assert!(s.fill_missing_hotkeys());
        assert_eq!(s.profiles["b"].hotkey.as_deref(), Some("Ctrl+Alt+2"));
        assert_eq!(s.profiles["c"].hotkey.as_deref(), Some(""));
    }

    #[test]
    fn hotkey_conflicts_and_renames() {
        let mut s = Store::with_defaults();
        let taken = Profile { hotkey: Some("Alt+Ctrl+1".into()), ..Profile::new(vec![400]) };
        assert!(s.upsert(None, "new", taken).is_err());
        s.active = Some("factory".into());
        let p = s.profiles["factory"].clone();
        s.upsert(Some("factory"), "fast", p).unwrap();
        assert_eq!(s.active.as_deref(), Some("fast"));
        assert!(!s.profiles.contains_key("factory"));
        assert!(s.upsert(None, "fast", Profile::new(vec![400])).is_err());
        assert!(s.upsert(None, "bad", Profile::new(vec![2525])).is_err());
    }

    #[test]
    fn colours_stay_put_and_order_ignores_case() {
        let mut s = Store::with_defaults();
        s.fill_missing_colors(8);
        let factory = s.profiles["factory"].color;
        s.upsert(None, "Aim", Profile::new(vec![400])).unwrap();
        s.fill_missing_colors(8);
        assert_eq!(s.profiles["factory"].color, factory);
        assert_ne!(s.profiles["Aim"].color, factory);
        assert_eq!(s.names_sorted(), ["Aim", "factory", "original"]);
        let p = s.profiles["Aim"].clone();
        s.upsert(Some("Aim"), "Zoom", Profile { color: None, ..p }).unwrap();
        assert!(s.profiles["Zoom"].color.is_some());
    }

    #[test]
    fn next_wraps_around() {
        let mut s = Store::with_defaults();
        assert_eq!(s.next_name(Model::default()).as_deref(), Some("factory"));
        s.active = Some("original".into());
        assert_eq!(s.next_name(Model::default()).as_deref(), Some("factory"));
    }

    #[test]
    fn next_skips_profiles_the_mouse_cannot_use() {
        let mut s = Store { profiles: BTreeMap::new(), ..Store::with_defaults() };
        assert_eq!(s.next_name(Model::default()), None);
        s.upsert(None, "a", Profile::new(vec![800])).unwrap();
        s.upsert(None, "b", Profile::new(vec![150])).unwrap();
        s.upsert(None, "c", Profile::new(vec![1600])).unwrap();
        s.active = Some("a".into());
        assert_eq!(s.next_name(Model::by_id("g502-hero").unwrap()).as_deref(), Some("b"));
        assert_eq!(s.next_name(Model::default()).as_deref(), Some("c"));
        // The active profile itself may be the one the mouse cannot use.
        s.active = Some("b".into());
        assert_eq!(s.next_name(Model::default()).as_deref(), Some("c"));
        // Nothing fits.
        s.remove("a").unwrap();
        s.remove("c").unwrap();
        assert_eq!(s.next_name(Model::default()), None);
    }

    #[test]
    fn aim_round_trips_and_validates() {
        let mut p = Profile::new(vec![800, 1600]);
        p.aim = Some(Aim { dpi: 400, button: AimButton::Back });
        let text = toml::to_string(&p).unwrap();
        let back: Profile = toml::from_str(&text).unwrap();
        assert_eq!(back, p);
        // Old files without a button mean the right button.
        let old: Profile = toml::from_str("stages = [800]\n[aim]\ndpi = 400\n").unwrap();
        assert_eq!(old.aim, Some(Aim { dpi: 400, button: AimButton::Right }));
        p.aim = Some(Aim { dpi: 2625, button: AimButton::Right });
        assert!(p.validate().is_err());
    }
}
