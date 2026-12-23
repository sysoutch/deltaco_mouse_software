//! Opens the DM220 receiver's vendor HID collection and exchanges feature reports.

use crate::model::UsbId;
use crate::protocol::{self, REPORT_ID, REPORT_LEN, Status};
use anyhow::{Context, Result, anyhow};
use hidapi::{HidApi, HidDevice};
use std::thread::sleep;
use std::time::Duration;

/// The command channel is the collection on the vendor usage page.
const VENDOR_USAGE_PAGE: u16 = 0xFF00;
/// The official app waits ~10 ms between a request and reading its reply.
const REPLY_DELAY: Duration = Duration::from_millis(10);
/// The receiver answers "device not functioning" while it relays a write to the mouse,
/// or while the mouse wakes up. A few short retries ride that out.
const READ_ATTEMPTS: u32 = 4;
const RETRY_DELAY: Duration = Duration::from_millis(60);
/// Gap between the two writes of a table change, so the mouse sees two separate stage switches.
const STAGE_SWITCH_DELAY: Duration = Duration::from_millis(40);

pub struct Receiver {
    dev: HidDevice,
    seq: u8,
}

impl Receiver {
    pub fn open(usb: UsbId) -> Result<Self> {
        let api = HidApi::new().context("HID init failed")?;
        let info = api
            .device_list()
            .find(|d| {
                d.vendor_id() == usb.vendor
                    && d.product_id() == usb.product
                    && d.usage_page() == VENDOR_USAGE_PAGE
            })
            .ok_or_else(|| anyhow!("DM220 receiver (USB {:04X}:{:04X}) not found. Is the dongle plugged in?", usb.vendor, usb.product))?;
        let dev = info.open_device(&api).context("Could not open the DM220 receiver")?;
        Ok(Self { dev, seq: 0 })
    }

    fn next_seq(&mut self) -> u8 {
        self.seq = self.seq.wrapping_add(1);
        self.seq
    }

    fn send(&self, packet: &[u8; REPORT_LEN]) -> Result<()> {
        self.dev.send_feature_report(packet).context("Sending to the receiver failed")
    }

    pub fn status(&mut self) -> Result<Status> {
        let mut last_error = None;
        for attempt in 0..READ_ATTEMPTS {
            if attempt > 0 {
                sleep(RETRY_DELAY);
            }
            match self.try_status() {
                Ok(status) => return Ok(status),
                Err(e) => last_error = Some(e),
            }
        }
        Err(last_error.unwrap_or_else(|| anyhow!("No reply from the receiver")))
    }

    /// Sends a prepared packet as is, for protocol experiments.
    pub fn send_raw(&mut self, packet: &[u8; REPORT_LEN]) -> Result<()> {
        self.send(packet)
    }

    /// The whole status reply, for debugging unknown fields.
    pub fn raw_status(&mut self) -> Result<Vec<u8>> {
        let seq = self.next_seq();
        self.send(&protocol::status_request(seq))?;
        sleep(REPLY_DELAY);
        let mut reply = [0u8; REPORT_LEN];
        reply[0] = REPORT_ID;
        let n = self.dev.get_feature_report(&mut reply).context("Reading from the receiver failed")?;
        Ok(reply[..n].to_vec())
    }

    fn try_status(&mut self) -> Result<Status> {
        let seq = self.next_seq();
        self.send(&protocol::status_request(seq))?;
        sleep(REPLY_DELAY);
        let mut reply = [0u8; REPORT_LEN];
        reply[0] = REPORT_ID;
        let n = self.dev.get_feature_report(&mut reply).context("Reading from the receiver failed")?;
        protocol::parse_status(&reply[..n]).map_err(|e| anyhow!(e))
    }

    /// Writes the stage table with the new values in effect at once, leaving the mouse on `stage`
    /// (1-based, clamped to the table). Returns the stage it ends on.
    ///
    /// The mouse only loads a stage's DPI when its current stage changes, so a single write that
    /// keeps it on the same stage would not change the speed until the DPI button is pressed.
    /// First switch it to another stage, then back to `stage` with the real table.
    pub fn set_dpi_stages(&mut self, stages: &[u32], stage: usize) -> Result<usize> {
        let stage = stage.clamp(1, stages.len().max(1));
        let mut detour = stages.to_vec();
        if detour.len() < 2 {
            detour.push(detour[0]);
        }
        let detour_stage = if stage == 1 { 2 } else { 1 };
        self.write_table(&detour, detour_stage)?;
        sleep(STAGE_SWITCH_DELAY);
        self.write_table(stages, stage)?;
        Ok(stage)
    }

    /// One write: the stage table with the mouse put on stage `current` (1-based). Takes effect
    /// at once only if `current` differs from the stage the mouse is on; used for hold-to-aim,
    /// where the caller knows the stage and needs the shortest switch.
    pub fn write_table(&mut self, stages: &[u32], current: usize) -> Result<()> {
        let seq = self.next_seq();
        let packet = protocol::dpi_stages_packet(seq, stages, current).map_err(|e| anyhow!(e))?;
        self.send(&packet)
    }
}

/// Collection the receiver sends mouse-side events on (DPI stage changes): generic desktop page,
/// usage 0, on interface 1.
const EVENT_USAGE_PAGE: u16 = 0x0001;
const EVENT_USAGE: u16 = 0x0000;
const EVENT_INTERFACE: i32 = 1;
const EVENT_REPORT_LEN: usize = 33;

/// Listens for the mouse changing DPI stage with its button.
pub struct StageEvents {
    dev: HidDevice,
}

impl StageEvents {
    pub fn open(usb: UsbId) -> Result<Self> {
        let api = HidApi::new().context("HID init failed")?;
        let info = api
            .device_list()
            .find(|d| {
                d.vendor_id() == usb.vendor
                    && d.product_id() == usb.product
                    && d.interface_number() == EVENT_INTERFACE
                    && d.usage_page() == EVENT_USAGE_PAGE
                    && d.usage() == EVENT_USAGE
            })
            .ok_or_else(|| anyhow!("DM220 receiver event channel not found."))?;
        let dev = info.open_device(&api).context("Could not open the receiver's event channel")?;
        Ok(Self { dev })
    }

    /// Waits up to `timeout` for a stage change. Ok(None) on timeout or any other report;
    /// an error means the receiver went away.
    pub fn next_stage(&self, timeout: Duration) -> Result<Option<u8>> {
        let mut buf = [0u8; EVENT_REPORT_LEN];
        let n = self.dev.read_timeout(&mut buf, timeout.as_millis() as i32).context("Receiver event read failed")?;
        Ok(protocol::parse_stage_report(&buf[..n]))
    }
}
