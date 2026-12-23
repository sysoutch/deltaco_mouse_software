//! What the app knows about each mouse model: its name, USB ids, DPI values and buttons. Every
//! model is one TOML file. Those in `mice/` are built in; more can be put in a `mice` folder next
//! to profiles.toml. How to talk to a mouse is code, so a file names one of the drivers.

use crate::config;
use crate::profiles::Profile;
use crate::protocol;
use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const BUILT_IN: [&str; 2] = [include_str!("../mice/dm220.toml"), include_str!("../mice/g502-hero.toml")];
/// Model the app assumes until it has seen a mouse.
const DEFAULT_ID: &str = "dm220";
const USER_DIR: &str = "mice";
/// Drivers send a DPI as 16 bits.
const DPI_LIMIT: u32 = u16::MAX as u32;

/// The code that talks to the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Driver {
    /// The DM220's receiver (`device`, `protocol`).
    Deltaco,
    /// Wired Logitech gaming mice with HID++ 2.0 and on-board profiles (`g502`, `hidpp`).
    LogitechHidpp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsbId {
    pub vendor: u16,
    pub product: u16,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct DpiValues {
    min: u32,
    max: u32,
    step: u32,
}

impl DpiValues {
    fn contains(self, dpi: u32) -> bool {
        (self.min..=self.max).contains(&dpi) && (dpi - self.min).is_multiple_of(self.step)
    }

    fn all(self) -> impl Iterator<Item = u32> {
        (self.min..=self.max).step_by(self.step as usize)
    }
}

/// Bits of the buttons the app handles, for drivers that report buttons. 0 = no such button.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Buttons {
    pub dpi_up: u16,
    pub dpi_down: u16,
    pub next_profile: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ModelFile {
    id: String,
    name: String,
    driver: Driver,
    usb: UsbId,
    dpi: Vec<DpiValues>,
    /// Has a battery and a USB receiver.
    #[serde(default)]
    wireless: bool,
    /// Colour the mouse shows for each stage, in stage order.
    #[serde(default)]
    stage_leds: Vec<String>,
    #[serde(default)]
    stage_button_text: String,
    #[serde(default)]
    profile_button_text: Option<String>,
    #[serde(default)]
    buttons: Buttons,
}

impl ModelFile {
    fn parse(text: &str) -> Result<Self> {
        let file: Self = toml::from_str(text)?;
        if file.id.is_empty() || file.name.trim().is_empty() {
            bail!("`id` and `name` cannot be empty");
        }
        if file.dpi.is_empty() {
            bail!("at least one [[dpi]] range is needed");
        }
        if let Some(d) = file.dpi.iter().find(|d| d.step == 0 || d.min == 0 || d.min > d.max || d.max > DPI_LIMIT) {
            bail!("the DPI range {}-{} in steps of {} is not possible", d.min, d.max, d.step);
        }
        if file.dpi.windows(2).any(|pair| pair[0].max >= pair[1].min) {
            bail!("the DPI ranges must go up and not overlap");
        }
        if file.driver == Driver::Deltaco
            && let Some(dpi) = file.dpi.iter().flat_map(|d| d.all()).find(|dpi| !protocol::is_valid_dpi(*dpi))
        {
            bail!("the deltaco driver cannot set {dpi} DPI");
        }
        Ok(file)
    }
}

struct Models {
    all: Vec<Model>,
    /// Files in the user's folder that could not be used, and why.
    problems: Vec<String>,
}

static MODELS: LazyLock<Models> = LazyLock::new(|| {
    let mut files: Vec<ModelFile> =
        BUILT_IN.iter().map(|text| ModelFile::parse(text).expect("built-in mouse file")).collect();
    let mut problems = Vec::new();
    if let Ok(dir) = Model::user_dir() {
        add_folder(&dir, &mut files, &mut problems);
    }
    // A receiver stays plugged in while its mouse is unused, so a mouse on a cable comes first.
    files.sort_by_key(|f| f.wireless);
    Models { all: files.into_iter().map(|f| Model(Box::leak(Box::new(f)))).collect(), problems }
});

/// Adds every .toml file in `dir`. One with the id of an existing model replaces it.
fn add_folder(dir: &Path, files: &mut Vec<ModelFile>, problems: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.retain(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("toml")));
    paths.sort();
    for path in paths {
        let file = std::fs::read_to_string(&path).context("could not be read").and_then(|t| ModelFile::parse(&t));
        match file {
            Ok(file) => {
                files.retain(|f| f.id != file.id);
                files.push(file);
            }
            Err(e) => problems.push(format!("{}: {e:#}", path.display())),
        }
    }
}

/// One mouse model. Cheap to copy; compares by id.
#[derive(Debug, Clone, Copy)]
pub struct Model(&'static ModelFile);

impl PartialEq for Model {
    fn eq(&self, other: &Self) -> bool {
        self.0.id == other.0.id
    }
}

impl Eq for Model {}

impl Default for Model {
    fn default() -> Self {
        Self::by_id(DEFAULT_ID).expect("the default mouse is built in")
    }
}

/// Saved as the id.
impl Serialize for Model {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.id())
    }
}

/// An id whose file is gone gives the default, so it never makes a settings file unreadable.
impl<'de> Deserialize<'de> for Model {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::by_id(&String::deserialize(deserializer)?).unwrap_or_default())
    }
}

impl Model {
    /// Every known model, in the order they are looked for. Read once, at the first use.
    pub fn all() -> &'static [Self] {
        &MODELS.all
    }

    /// Files in `user_dir` that could not be used, and why.
    pub fn problems() -> &'static [String] {
        &MODELS.problems
    }

    /// Where users can put files for more mice: `%APPDATA%\dpi-switcher\mice`.
    pub fn user_dir() -> Result<PathBuf> {
        Ok(config::dir()?.join(USER_DIR))
    }

    pub fn by_id(id: &str) -> Option<Self> {
        Self::all().iter().copied().find(|m| m.id() == id)
    }

    pub fn id(self) -> &'static str {
        &self.0.id
    }

    pub fn name(self) -> &'static str {
        &self.0.name
    }

    pub fn driver(self) -> Driver {
        self.0.driver
    }

    pub fn usb(self) -> UsbId {
        self.0.usb
    }

    pub fn buttons(self) -> Buttons {
        self.0.buttons
    }

    /// Has a battery and a USB receiver.
    pub fn wireless(self) -> bool {
        self.0.wireless
    }

    /// Colour the mouse shows for each stage; empty if it shows none.
    pub fn stage_leds(self) -> &'static [String] {
        &self.0.stage_leds
    }

    /// How the mouse's own buttons move through a profile's stages, for the settings window.
    pub fn stage_button_text(self) -> &'static str {
        &self.0.stage_button_text
    }

    /// Describes the button that switches profiles, if the mouse has one.
    pub fn profile_button_text(self) -> Option<&'static str> {
        self.0.profile_button_text.as_deref().filter(|_| self.0.buttons.next_profile != 0)
    }

    /// The DPI values the sensor supports, in words.
    pub fn dpi_text(self) -> String {
        let ranges = &self.0.dpi;
        let one_step = ranges.iter().all(|d| d.step == ranges[0].step);
        let texts: Vec<String> = ranges
            .iter()
            .map(|d| if one_step { format!("{}-{}", d.min, d.max) } else { format!("{}-{} (steps of {})", d.min, d.max, d.step) })
            .collect();
        let text = texts.join(" and ");
        if one_step { format!("{text}, in steps of {}", ranges[0].step) } else { text }
    }

    /// Every DPI value the sensor supports, lowest first.
    pub fn valid_dpis(self) -> Vec<u32> {
        self.0.dpi.iter().flat_map(|d| d.all()).collect()
    }

    pub fn supports_dpi(self, dpi: u32) -> bool {
        self.0.dpi.iter().any(|d| d.contains(dpi))
    }

    /// Checks that this mouse can do everything in `profile`, which may have been made for
    /// another model.
    pub fn check(self, profile: &Profile) -> Result<()> {
        profile.validate()?;
        match profile.dpis().find(|d| !self.supports_dpi(*d)) {
            Some(dpi) => Err(anyhow!("The {} has no {dpi} DPI. It has {}.", self.name(), self.dpi_text())),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r#"
        id = "test"
        name = "Test mouse"
        driver = "logitech-hidpp"
        usb = { vendor = 0x046D, product = 0x0001 }
        dpi = [{ min = 200, max = 400, step = 50 }, { min = 500, max = 900, step = 200 }]
    "#;

    fn built_in(id: &str) -> Model {
        let file = BUILT_IN.iter().map(|t| ModelFile::parse(t).unwrap()).find(|f| f.id == id).unwrap();
        Model(Box::leak(Box::new(file)))
    }

    #[test]
    fn built_in_mice() {
        let dm220 = built_in("dm220");
        assert!(dm220.valid_dpis().into_iter().eq(protocol::all_valid_dpis()));
        assert_eq!(dm220.dpi_text(), "200-2400 and 3000-4800, in steps of 100");
        assert_eq!((dm220.stage_leds().len(), dm220.profile_button_text()), (protocol::STAGE_COUNT, None));

        let g502 = built_in("g502-hero");
        let dpis = g502.valid_dpis();
        assert_eq!((dpis.len(), dpis[0], dpis[510]), (511, 100, 25600));
        assert_eq!((g502.usb().vendor, g502.usb().product), (0x046D, 0xC08B));
        assert!(g502.profile_button_text().is_some());
    }

    #[test]
    fn each_mouse_checks_profiles() {
        let fast = Profile::new(vec![800, 25600]);
        assert!(built_in("g502-hero").check(&fast).is_ok());
        assert!(built_in("dm220").check(&fast).is_err());
        assert!(built_in("g502-hero").check(&Profile::new(vec![825])).is_err());
    }

    #[test]
    fn steps_count_from_the_start_of_each_range() {
        let model = Model(Box::leak(Box::new(ModelFile::parse(EXAMPLE).unwrap())));
        assert_eq!(model.valid_dpis(), [200, 250, 300, 350, 400, 500, 700, 900]);
        assert!(model.valid_dpis().iter().all(|d| model.supports_dpi(*d)));
        assert!(!model.supports_dpi(600));
        assert_eq!(model.dpi_text(), "200-400 (steps of 50) and 500-900 (steps of 200)");
    }

    #[test]
    fn mistakes_in_a_file_are_refused() {
        for (from, to) in [
            ("step = 50", "step = 0"),
            ("max = 400", "max = 600"),
            ("max = 900", "max = 90000"),
            ("name = \"Test mouse\"", "name = \" \""),
            ("logitech-hidpp", "unknown"),
            // The DM220's protocol has no 250 DPI.
            ("logitech-hidpp", "deltaco"),
            ("name =", "nmae = 1\nname ="),
        ] {
            assert!(EXAMPLE.contains(from) && ModelFile::parse(&EXAMPLE.replace(from, to)).is_err(), "{to}");
        }
    }

    #[test]
    fn a_folder_adds_and_replaces_mice() {
        let dir = std::env::temp_dir().join(format!("dpi-switcher-mice-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("new.toml"), EXAMPLE).unwrap();
        std::fs::write(dir.join("own.toml"), BUILT_IN[0].replace("Deltaco DM220", "My DM220")).unwrap();
        std::fs::write(dir.join("broken.toml"), "id = 1").unwrap();
        std::fs::write(dir.join("notes.txt"), "not a mouse").unwrap();
        let mut files: Vec<ModelFile> = BUILT_IN.iter().map(|t| ModelFile::parse(t).unwrap()).collect();
        let mut problems = Vec::new();
        add_folder(&dir, &mut files, &mut problems);
        std::fs::remove_dir_all(&dir).unwrap();
        let mut names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["Logitech G502 HERO", "My DM220", "Test mouse"]);
        assert!(problems.len() == 1 && problems[0].contains("broken.toml"));
    }

    #[test]
    fn saved_ids_survive_a_missing_file() {
        #[derive(Serialize, Deserialize)]
        struct Saved {
            mouse: Model,
        }
        let text = toml::to_string(&Saved { mouse: Model::by_id("g502-hero").unwrap() }).unwrap();
        assert_eq!(text.trim(), "mouse = \"g502-hero\"");
        assert_eq!(toml::from_str::<Saved>(&text).unwrap().mouse.id(), "g502-hero");
        assert_eq!(toml::from_str::<Saved>("mouse = \"gone\"").unwrap().mouse, Model::default());
    }
}
