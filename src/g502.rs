//! Talks to a wired Logitech mouse with on-board profiles over HID++ 2.0. Made for and tested with
//! the G502 HERO.
//!
//! Nothing here writes the mouse's profile memory: DPI and mode changes are temporary and gone
//! once the mouse is unplugged.

use crate::hidpp::{self, DpiRange, Params, Reply};
use crate::model::UsbId;
use anyhow::{Context, Result, anyhow, bail};
use hidapi::{HidApi, HidDevice};
use std::time::{Duration, Instant};

/// Windows splits the vendor interface into one collection per report size; usage 2 carries the
/// 20-byte reports, which are enough for everything used here.
const USAGE_PAGE: u16 = 0xFF00;
const USAGE_LONG: u16 = 0x0002;
const REPLY_TIMEOUT: Duration = Duration::from_millis(1000);

const FEATURE_ROOT_INDEX: u8 = 0;
pub const FEATURE_DPI: u16 = 0x2201;
pub const FEATURE_PROFILES: u16 = 0x8100;
/// Reports every button press, whatever the button is set to do.
pub const FEATURE_BUTTON_SPY: u16 = 0x8110;
/// These mice have one sensor.
const SENSOR: u8 = 0;

/// Who decides DPI and buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The profile stored in the mouse.
    Onboard,
    /// Software on the PC.
    Host,
}

impl Mode {
    fn code(self) -> u8 {
        match self {
            Self::Onboard => 1,
            Self::Host => 2,
        }
    }
}

/// Shape of the profile memory.
#[derive(Debug, Clone)]
pub struct MemoryInfo {
    pub memory_model: u8,
    pub profile_format: u8,
    pub profile_count: u8,
    pub button_count: u8,
    pub sector_count: u8,
    pub sector_size: u16,
}

/// The DPI part of a stored profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnboardDpi {
    /// 0-based stage the mouse starts on.
    pub default_stage: u8,
    /// 0-based stage used while the DPI shift button is held.
    pub shift_stage: u8,
    /// 0 = stage not used.
    pub stages: [u16; 5],
}

/// Something the mouse reports on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The mouse switched to another stage of its stored profile (0-based). Onboard mode only.
    Stage(u8),
    /// Memory sector of the stored profile the mouse switched to.
    Profile(u16),
    /// All buttons held right now, one bit each. Only while the button spy is on.
    Buttons(u16),
}

pub struct G502 {
    dev: HidDevice,
    dpi_index: u8,
    profiles_index: u8,
    spy_index: u8,
}

impl G502 {
    pub fn open(usb: UsbId) -> Result<Self> {
        let api = HidApi::new().context("HID init failed")?;
        let info = api
            .device_list()
            .find(|d| {
                d.vendor_id() == usb.vendor
                    && d.product_id() == usb.product
                    && d.usage_page() == USAGE_PAGE
                    && d.usage() == USAGE_LONG
            })
            .ok_or_else(|| anyhow!("Logitech mouse (USB {:04X}:{:04X}) not found. Is it plugged in?", usb.vendor, usb.product))?;
        let dev = info.open_device(&api).context("Could not open the Logitech mouse")?;
        let mut mouse = Self { dev, dpi_index: 0, profiles_index: 0, spy_index: 0 };
        mouse.dpi_index = mouse.feature_index(FEATURE_DPI)?;
        mouse.profiles_index = mouse.feature_index(FEATURE_PROFILES)?;
        mouse.spy_index = mouse.feature_index(FEATURE_BUTTON_SPY)?;
        Ok(mouse)
    }

    fn call(&self, feature_index: u8, function: u8, params: &[u8]) -> Result<Params> {
        let request = hidpp::request(feature_index, function, params);
        let mut buf = [0u8; hidpp::REPORT_LEN];
        // Every open handle receives every reply: throw away what other handles asked for.
        while self.dev.read_timeout(&mut buf, 0).context("Reading from the mouse failed")? > 0 {}
        self.dev.write(&request).context("Sending to the mouse failed")?;
        let end = Instant::now() + REPLY_TIMEOUT;
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            let n = self.dev.read_timeout(&mut buf, left.as_millis() as i32).context("Reading from the mouse failed")?;
            match hidpp::parse_reply(&request, &buf[..n]) {
                Reply::Answer(params) => return Ok(params),
                Reply::Error(code) => bail!("The mouse refused: {} (code {code})", hidpp::error_text(code)),
                Reply::Unrelated => {}
            }
        }
        bail!("No reply from the mouse")
    }

    fn feature_index(&self, feature: u16) -> Result<u8> {
        let reply = self.call(FEATURE_ROOT_INDEX, 0, &feature.to_be_bytes())?;
        match reply[0] {
            0 => bail!("The mouse has no feature {feature:#06x}"),
            index => Ok(index),
        }
    }

    pub fn dpi_range(&self) -> Result<DpiRange> {
        let reply = self.call(self.dpi_index, 1, &[SENSOR])?;
        hidpp::parse_dpi_list(&reply[1..]).ok_or_else(|| anyhow!("The mouse sent an empty DPI list"))
    }

    pub fn dpi(&self) -> Result<u16> {
        Ok(hidpp::be16(&self.call(self.dpi_index, 2, &[SENSOR])?[1..]))
    }

    /// Changes the DPI at once, until the stage changes or the mouse is unplugged.
    pub fn set_dpi(&self, dpi: u16) -> Result<()> {
        let [hi, lo] = dpi.to_be_bytes();
        self.call(self.dpi_index, 3, &[SENSOR, hi, lo])?;
        Ok(())
    }

    pub fn mode(&self) -> Result<Mode> {
        match self.call(self.profiles_index, 2, &[])?[0] {
            1 => Ok(Mode::Onboard),
            2 => Ok(Mode::Host),
            other => bail!("Unknown mode {other}"),
        }
    }

    pub fn set_mode(&self, mode: Mode) -> Result<()> {
        self.call(self.profiles_index, 1, &[mode.code()])?;
        Ok(())
    }

    pub fn memory_info(&self) -> Result<MemoryInfo> {
        let r = self.call(self.profiles_index, 0, &[])?;
        Ok(MemoryInfo {
            memory_model: r[0],
            profile_format: r[1],
            profile_count: r[3],
            button_count: r[5],
            sector_count: r[6],
            sector_size: hidpp::be16(&r[7..]),
        })
    }

    /// Memory sector of the profile in use (0x01xx = a factory profile in ROM).
    pub fn current_profile_sector(&self) -> Result<u16> {
        Ok(hidpp::be16(&self.call(self.profiles_index, 4, &[])?))
    }

    /// 0-based DPI stage of the stored profile.
    pub fn current_stage(&self) -> Result<u8> {
        Ok(self.call(self.profiles_index, 0xB, &[])?[0])
    }

    /// Switches to another stage of the stored profile. Onboard mode only.
    pub fn set_stage(&self, stage: u8) -> Result<()> {
        self.call(self.profiles_index, 0xC, &[stage])?;
        Ok(())
    }

    /// Turns `Event::Buttons` on or off.
    pub fn set_button_spy(&self, on: bool) -> Result<()> {
        self.call(self.spy_index, if on { 1 } else { 2 }, &[])?;
        Ok(())
    }

    /// Reads a whole memory sector and checks its CRC.
    pub fn read_sector(&self, sector: u16, size: u16) -> Result<Vec<u8>> {
        let block = hidpp::PARAM_COUNT as u16;
        if size < block {
            bail!("Unexpected sector size {size}");
        }
        let mut data = vec![0u8; usize::from(size)];
        for start in (0..size).step_by(hidpp::PARAM_COUNT) {
            // Reading past the end is refused, so the last block overlaps the one before it.
            let offset = start.min(size - block);
            let [s1, s0] = sector.to_be_bytes();
            let [o1, o0] = offset.to_be_bytes();
            let bytes = self.call(self.profiles_index, 5, &[s1, s0, o1, o0])?;
            data[usize::from(offset)..][..hidpp::PARAM_COUNT].copy_from_slice(&bytes);
        }
        let (body, stored) = data.split_at(data.len() - 2);
        if hidpp::crc(body) != hidpp::be16(stored) {
            bail!("Sector {sector:#06x} has a wrong checksum");
        }
        Ok(data)
    }

    /// Waits up to `timeout` for the mouse to report something. Ok(None) on timeout or an
    /// unknown report; an error means the mouse went away. Events that arrive while a call
    /// waits for its reply are lost.
    pub fn next_event(&self, timeout: Duration) -> Result<Option<Event>> {
        Ok(self.parse_event(&self.next_report(timeout)?))
    }

    /// The next raw report, whatever it means; empty on timeout.
    pub fn next_report(&self, timeout: Duration) -> Result<Vec<u8>> {
        let mut buf = [0u8; hidpp::REPORT_LEN];
        let n = self.dev.read_timeout(&mut buf, timeout.as_millis() as i32).context("Reading from the mouse failed")?;
        Ok(buf[..n].to_vec())
    }

    pub fn parse_event(&self, report: &[u8]) -> Option<Event> {
        hidpp::parse_event(report).and_then(|(feature, event, params)| match event {
            0 if feature == self.spy_index => Some(Event::Buttons(hidpp::be16(&params))),
            0 if feature == self.profiles_index => Some(Event::Profile(hidpp::be16(&params))),
            1 if feature == self.profiles_index => Some(Event::Stage(params[0])),
            _ => None,
        })
    }
}

/// DPI settings at the start of a profile sector. Unlike HID++ messages, the values stored there
/// are little-endian.
pub fn parse_onboard_dpi(sector: &[u8]) -> OnboardDpi {
    let stage = |i: usize| match u16::from_le_bytes([sector[3 + 2 * i], sector[4 + 2 * i]]) {
        // Erased memory: stage not used.
        0xFFFF => 0,
        dpi => dpi,
    };
    OnboardDpi { default_stage: sector[1], shift_stage: sector[2], stages: std::array::from_fn(stage) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onboard_dpi_is_little_endian() {
        let sector = [1, 1, 0, 0x90, 0x01, 0x20, 0x03, 0x40, 0x06, 0, 0, 0xFF, 0xFF, 9];
        let dpi = parse_onboard_dpi(&sector);
        assert_eq!(dpi, OnboardDpi { default_stage: 1, shift_stage: 0, stages: [400, 800, 1600, 0, 0] });
    }
}
