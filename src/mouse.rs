//! The mouse that is plugged in, whichever supported model it is. The CLI and the desktop app go
//! through this; the model-specific parts live in `device`/`protocol` and `g502`/`hidpp`.

use crate::device::{Receiver, StageEvents};
use crate::g502::{self, Event, G502, Mode};
use crate::profiles::Profile;
use crate::protocol;
use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Model {
    #[default]
    Dm220,
    G502Hero,
}

impl Model {
    pub const ALL: [Self; 2] = [Self::G502Hero, Self::Dm220];

    pub fn name(self) -> &'static str {
        match self {
            Self::Dm220 => "Deltaco DM220",
            Self::G502Hero => "Logitech G502 HERO",
        }
    }

    /// Has a battery and a USB receiver.
    pub fn wireless(self) -> bool {
        self == Self::Dm220
    }

    /// Shows each stage in its own LED colour.
    pub fn has_stage_leds(self) -> bool {
        self == Self::Dm220
    }

    /// How the mouse's own buttons move through a profile's stages, for the settings window.
    pub fn stage_button_text(self) -> &'static str {
        match self {
            Self::Dm220 => "The DPI button under the wheel steps through these in order.",
            Self::G502Hero => "The two DPI buttons beside the left click step up and down through these.",
        }
    }

    /// Has a button that the app can use to switch profiles (`StageEvent::NextProfile`).
    pub fn has_profile_button(self) -> bool {
        self == Self::G502Hero
    }

    /// The DPI values the sensor supports, in words.
    pub fn dpi_text(self) -> &'static str {
        match self {
            Self::Dm220 => "200-2400 and 3000-4800, in steps of 100",
            Self::G502Hero => "100-25600, in steps of 50",
        }
    }

    /// Every DPI value the sensor supports, lowest first.
    pub fn valid_dpis(self) -> Vec<u32> {
        match self {
            Self::Dm220 => protocol::all_valid_dpis().collect(),
            Self::G502Hero => (g502::DPI_MIN..=g502::DPI_MAX).step_by(g502::DPI_STEP as usize).collect(),
        }
    }

    pub fn supports_dpi(self, dpi: u32) -> bool {
        match self {
            Self::Dm220 => protocol::is_valid_dpi(dpi),
            Self::G502Hero => (g502::DPI_MIN..=g502::DPI_MAX).contains(&dpi) && dpi.is_multiple_of(g502::DPI_STEP),
        }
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MouseStatus {
    pub battery_percent: Option<u8>,
    pub firmware: Option<String>,
    /// 1-based stage the mouse is on, if it knows. The G502 HERO does not know the app's stages.
    pub stage: Option<u8>,
}

pub enum Mouse {
    Dm220(Receiver),
    G502Hero(G502),
}

impl Mouse {
    /// Opens the supported mouse that is plugged in; the G502 HERO if both are.
    pub fn open() -> Result<Self> {
        if let Some(mouse) = G502::find()? {
            return Ok(Self::G502Hero(mouse));
        }
        Receiver::open().map(Self::Dm220).map_err(|e| anyhow!("No G502 HERO found, and no DM220 either: {e:#}"))
    }

    pub fn model(&self) -> Model {
        match self {
            Self::Dm220(_) => Model::Dm220,
            Self::G502Hero(_) => Model::G502Hero,
        }
    }

    pub fn status(&mut self) -> Result<MouseStatus> {
        match self {
            Self::Dm220(receiver) => receiver.status().map(|s| MouseStatus {
                battery_percent: Some(s.battery_percent),
                firmware: Some(s.firmware),
                stage: s.stage,
            }),
            // Any reply shows that the mouse is there.
            Self::G502Hero(mouse) => {
                mouse.mode().map(|_| MouseStatus { battery_percent: None, firmware: None, stage: None })
            }
        }
    }

    /// Puts `stages` in effect with the mouse on `stage` (1-based, clamped). Returns that stage.
    pub fn set_dpi_stages(&mut self, stages: &[u32], stage: usize) -> Result<usize> {
        match self {
            Self::Dm220(receiver) => receiver.set_dpi_stages(stages, stage),
            Self::G502Hero(mouse) => {
                let stage = stage.clamp(1, stages.len().max(1));
                mouse.set_dpi(stage_dpi(stages, stage)?)?;
                Ok(stage)
            }
        }
    }

    /// Switches to `aim_dpi` for as long as a button is held; `home` is the stage to return to.
    pub fn start_aim(&mut self, stages: &[u32], home: usize, aim_dpi: u32) -> Result<()> {
        match self {
            Self::Dm220(receiver) => {
                let (table, current) = aim_table(stages, home, aim_dpi);
                receiver.write_table(&table, current)
            }
            Self::G502Hero(mouse) => mouse.set_dpi(u16::try_from(aim_dpi)?),
        }
    }

    pub fn end_aim(&mut self, stages: &[u32], home: usize) -> Result<()> {
        match self {
            Self::Dm220(receiver) => receiver.write_table(stages, home),
            Self::G502Hero(mouse) => mouse.set_dpi(stage_dpi(stages, home)?),
        }
    }

    /// True if the mouse follows its own memory and needs the app to take over (again) before a
    /// profile works fully. Never the case for the DM220, which keeps the stages it was sent.
    pub fn needs_take_over(&self) -> Result<bool> {
        match self {
            Self::Dm220(_) => Ok(false),
            Self::G502Hero(mouse) => Ok(mouse.mode()? == Mode::Onboard),
        }
    }

    /// Lets the app handle the DPI buttons, for as long as it runs. See `MouseEvents`.
    pub fn take_over(&mut self) -> Result<()> {
        match self {
            Self::Dm220(_) => Ok(()),
            Self::G502Hero(mouse) => {
                mouse.set_mode(Mode::Host)?;
                mouse.set_button_spy(true)
            }
        }
    }

    /// Undoes `take_over`: the mouse goes back to the profile in its own memory.
    pub fn release(&mut self) -> Result<()> {
        match self {
            Self::Dm220(_) => Ok(()),
            Self::G502Hero(mouse) => {
                if mouse.mode()? == Mode::Onboard {
                    return Ok(());
                }
                mouse.set_button_spy(false)?;
                mouse.set_mode(Mode::Onboard)?;
                // Selecting the stage makes the mouse load that stage's stored DPI.
                mouse.set_stage(mouse.current_stage()?)
            }
        }
    }
}

fn stage_dpi(stages: &[u32], stage: usize) -> Result<u16> {
    let dpi = stage.checked_sub(1).and_then(|i| stages.get(i)).ok_or_else(|| anyhow!("There is no stage {stage}"))?;
    Ok(u16::try_from(*dpi)?)
}

/// The DM220 table for aiming: the profile's stages (at least two), with the aim DPI in a stage
/// other than `home` and that stage selected, so the mouse switches stage and loads it.
fn aim_table(stages: &[u32], home: usize, aim_dpi: u32) -> (Vec<u32>, usize) {
    let mut table = stages.to_vec();
    if table.len() < 2 {
        table.push(table[0]);
    }
    let aim_stage = if home == 1 { 2 } else { 1 };
    table[aim_stage - 1] = aim_dpi;
    (table, aim_stage)
}

/// What one of the mouse's DPI or profile buttons did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageEvent {
    /// The mouse switched to this stage itself (1-based).
    Switched(u8),
    /// The user asked for a higher (+1) or lower (-1) stage; the app has to switch.
    Step(i8),
    /// The user pressed the profile button.
    NextProfile,
}

/// The stage a DPI-button step leads to: stops at the first and last stage.
pub fn step_stage(current: usize, step: i8, count: usize) -> usize {
    current.saturating_add_signed(isize::from(step)).clamp(1, count.max(1))
}

/// Listens for the mouse's DPI and profile buttons.
pub enum MouseEvents {
    Dm220(StageEvents),
    G502Hero { mouse: G502, held: u16 },
}

impl MouseEvents {
    pub fn open() -> Result<Self> {
        match G502::find()? {
            Some(mouse) => Ok(Self::G502Hero { mouse, held: 0 }),
            None => StageEvents::open().map(Self::Dm220),
        }
    }

    pub fn model(&self) -> Model {
        match self {
            Self::Dm220(_) => Model::Dm220,
            Self::G502Hero { .. } => Model::G502Hero,
        }
    }

    /// Waits up to `timeout`. Ok(None) if nothing relevant happened; an error means the mouse
    /// went away.
    pub fn next(&mut self, timeout: Duration) -> Result<Option<StageEvent>> {
        match self {
            Self::Dm220(events) => Ok(events.next_stage(timeout)?.map(StageEvent::Switched)),
            Self::G502Hero { mouse, held } => Ok(match mouse.next_event(timeout)? {
                Some(Event::Buttons(now)) => {
                    let pressed = now & !*held;
                    *held = now;
                    g502_press(pressed)
                }
                Some(Event::Stage(stage)) => Some(StageEvent::Switched(stage + 1)),
                Some(Event::Profile(_)) | None => None,
            }),
        }
    }
}

fn g502_press(pressed: u16) -> Option<StageEvent> {
    if pressed & g502::BUTTON_DPI_UP != 0 {
        Some(StageEvent::Step(1))
    } else if pressed & g502::BUTTON_DPI_DOWN != 0 {
        Some(StageEvent::Step(-1))
    } else if pressed & g502::BUTTON_G9 != 0 {
        Some(StageEvent::NextProfile)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aim_goes_to_another_stage() {
        assert_eq!(aim_table(&[800, 1600, 3200], 1, 400), (vec![800, 400, 3200], 2));
        assert_eq!(aim_table(&[800, 1600, 3200], 3, 400), (vec![400, 1600, 3200], 1));
        // One-stage profiles get a second stage to switch to.
        assert_eq!(aim_table(&[800], 1, 400), (vec![800, 400], 2));
    }

    #[test]
    fn steps_stop_at_the_ends() {
        assert_eq!(step_stage(1, 1, 3), 2);
        assert_eq!(step_stage(3, 1, 3), 3);
        assert_eq!(step_stage(1, -1, 3), 1);
        // The profile got shorter since the stage was set.
        assert_eq!(step_stage(5, -1, 2), 2);
    }

    #[test]
    fn each_model_has_its_own_dpis() {
        for model in Model::ALL {
            assert!(model.valid_dpis().iter().all(|d| model.supports_dpi(*d)));
        }
        let fast = Profile::new(vec![800, 25600]);
        assert!(Model::G502Hero.check(&fast).is_ok());
        assert!(Model::Dm220.check(&fast).is_err());
        assert!(Model::G502Hero.check(&Profile::new(vec![825])).is_err());
    }

    #[test]
    fn g502_buttons_do_their_own_thing() {
        assert_eq!(g502_press(0x80), Some(StageEvent::Step(1)));
        assert_eq!(g502_press(0x40), Some(StageEvent::Step(-1)));
        assert_eq!(g502_press(0x100), Some(StageEvent::NextProfile));
        // Every other button, the wheel's tilt included.
        assert_eq!(g502_press(0x63F), None);
    }
}
