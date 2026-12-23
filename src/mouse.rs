//! The mouse that is plugged in, whichever supported model it is. The CLI and the desktop app go
//! through this. What differs between models is in their files (`model`); how to talk to them is
//! in the drivers `device`/`protocol` and `g502`/`hidpp`.

use crate::device::{Receiver, StageEvents};
use crate::g502::{Event, G502, Mode};
use crate::model::{Buttons, Driver, Model};
use anyhow::{Context, Result, anyhow, bail};
use hidapi::HidApi;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MouseStatus {
    pub battery_percent: Option<u8>,
    pub firmware: Option<String>,
    /// 1-based stage the mouse is on, if it knows. A Logitech mouse does not know the app's stages.
    pub stage: Option<u8>,
}

/// The first model that is plugged in.
fn find() -> Result<Model> {
    let api = HidApi::new().context("HID init failed")?;
    let plugged_in = |m: &Model| {
        let usb = m.usb();
        api.device_list().any(|d| d.vendor_id() == usb.vendor && d.product_id() == usb.product)
    };
    if let Some(model) = Model::all().iter().copied().find(plugged_in) {
        return Ok(model);
    }
    let names: Vec<&str> = Model::all().iter().map(|m| m.name()).collect();
    bail!("No supported mouse found. Is one of these plugged in: {}?", names.join(", "))
}

enum Device {
    Deltaco(Receiver),
    Hidpp(G502),
}

pub struct Mouse {
    model: Model,
    device: Device,
}

impl Mouse {
    /// Opens the supported mouse that is plugged in. With more than one, a wired one
    /// goes first.
    pub fn open() -> Result<Self> {
        let model = find()?;
        let device = match model.driver() {
            Driver::Deltaco => Device::Deltaco(Receiver::open(model.usb())?),
            Driver::LogitechHidpp => Device::Hidpp(G502::open(model.usb())?),
        };
        Ok(Self { model, device })
    }

    pub fn model(&self) -> Model {
        self.model
    }

    /// True if the mouse knows all stages of a profile. Otherwise it only knows the current DPI
    /// and the app does the switching.
    pub fn stores_stages(&self) -> bool {
        matches!(self.device, Device::Deltaco(_))
    }

    pub fn status(&mut self) -> Result<MouseStatus> {
        match &mut self.device {
            Device::Deltaco(receiver) => receiver.status().map(|s| MouseStatus {
                battery_percent: Some(s.battery_percent),
                firmware: Some(s.firmware),
                stage: s.stage,
            }),
            // Any reply shows that the mouse is there.
            Device::Hidpp(mouse) => {
                mouse.mode().map(|_| MouseStatus { battery_percent: None, firmware: None, stage: None })
            }
        }
    }

    /// Puts `stages` in effect with the mouse on `stage` (1-based, clamped). Returns that stage.
    pub fn set_dpi_stages(&mut self, stages: &[u32], stage: usize) -> Result<usize> {
        match &mut self.device {
            Device::Deltaco(receiver) => receiver.set_dpi_stages(stages, stage),
            Device::Hidpp(mouse) => {
                let stage = stage.clamp(1, stages.len().max(1));
                mouse.set_dpi(stage_dpi(stages, stage)?)?;
                Ok(stage)
            }
        }
    }

    /// Switches to `aim_dpi` for as long as a button is held; `home` is the stage to return to.
    pub fn start_aim(&mut self, stages: &[u32], home: usize, aim_dpi: u32) -> Result<()> {
        match &mut self.device {
            Device::Deltaco(receiver) => {
                let (table, current) = aim_table(stages, home, aim_dpi);
                receiver.write_table(&table, current)
            }
            Device::Hidpp(mouse) => mouse.set_dpi(u16::try_from(aim_dpi)?),
        }
    }

    pub fn end_aim(&mut self, stages: &[u32], home: usize) -> Result<()> {
        match &mut self.device {
            Device::Deltaco(receiver) => receiver.write_table(stages, home),
            Device::Hidpp(mouse) => mouse.set_dpi(stage_dpi(stages, home)?),
        }
    }

    /// True if the mouse follows its own memory and needs the app to take over (again) before a
    /// profile works fully. Never the case for the DM220, which keeps the stages it was sent.
    pub fn needs_take_over(&self) -> Result<bool> {
        match &self.device {
            Device::Deltaco(_) => Ok(false),
            Device::Hidpp(mouse) => Ok(mouse.mode()? == Mode::Onboard),
        }
    }

    /// Lets the app handle the DPI buttons, for as long as it runs. See `MouseEvents`.
    pub fn take_over(&mut self) -> Result<()> {
        match &mut self.device {
            Device::Deltaco(_) => Ok(()),
            Device::Hidpp(mouse) => {
                mouse.set_mode(Mode::Host)?;
                mouse.set_button_spy(true)
            }
        }
    }

    /// Undoes `take_over`: the mouse goes back to the profile in its own memory.
    pub fn release(&mut self) -> Result<()> {
        match &mut self.device {
            Device::Deltaco(_) => Ok(()),
            Device::Hidpp(mouse) => {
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

enum Source {
    Deltaco(StageEvents),
    Hidpp { mouse: G502, held: u16 },
}

/// Listens for the mouse's DPI and profile buttons.
pub struct MouseEvents {
    model: Model,
    source: Source,
}

impl MouseEvents {
    pub fn open() -> Result<Self> {
        let model = find()?;
        let source = match model.driver() {
            Driver::Deltaco => Source::Deltaco(StageEvents::open(model.usb())?),
            Driver::LogitechHidpp => Source::Hidpp { mouse: G502::open(model.usb())?, held: 0 },
        };
        Ok(Self { model, source })
    }

    pub fn model(&self) -> Model {
        self.model
    }

    /// Waits up to `timeout`. Ok(None) if nothing relevant happened; an error means the mouse
    /// went away.
    pub fn next(&mut self, timeout: Duration) -> Result<Option<StageEvent>> {
        match &mut self.source {
            Source::Deltaco(events) => Ok(events.next_stage(timeout)?.map(StageEvent::Switched)),
            Source::Hidpp { mouse, held } => Ok(match mouse.next_event(timeout)? {
                Some(Event::Buttons(now)) => {
                    let pressed = now & !*held;
                    *held = now;
                    button_press(self.model.buttons(), pressed)
                }
                Some(Event::Stage(stage)) => Some(StageEvent::Switched(stage + 1)),
                Some(Event::Profile(_)) | None => None,
            }),
        }
    }
}

fn button_press(buttons: Buttons, pressed: u16) -> Option<StageEvent> {
    if pressed & buttons.dpi_up != 0 {
        Some(StageEvent::Step(1))
    } else if pressed & buttons.dpi_down != 0 {
        Some(StageEvent::Step(-1))
    } else if pressed & buttons.next_profile != 0 {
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
    fn g502_buttons_do_their_own_thing() {
        let buttons = Model::by_id("g502-hero").unwrap().buttons();
        assert_eq!(button_press(buttons, 0x80), Some(StageEvent::Step(1)));
        assert_eq!(button_press(buttons, 0x40), Some(StageEvent::Step(-1)));
        assert_eq!(button_press(buttons, 0x100), Some(StageEvent::NextProfile));
        // Every other button, the wheel's tilt included.
        assert_eq!(button_press(buttons, 0x63F), None);
        // A mouse without these buttons.
        assert_eq!(button_press(Buttons::default(), 0xFFFF), None);
    }
}
