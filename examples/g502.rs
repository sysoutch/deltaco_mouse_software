//! Checks that a Logitech G502 HERO can be read and controlled.
//!
//! cargo run --example g502            read settings, change nothing
//! cargo run --example g502 test       change the DPI for a moment and put it back
//! cargo run --example g502 buttons    asks you to press buttons and prints what the mouse reports
//! cargo run --example g502 watch      prints everything the mouse reports for two minutes; the app may run
use anyhow::{Context, Result, bail};
use dpi_switcher::g502::{G502, Mode, parse_onboard_dpi};
use dpi_switcher::model::{Model, UsbId};
use std::thread::sleep;
use std::time::{Duration, Instant};

const TEST_DPIS: [u16; 2] = [400, 3200];
const TEST_HOLD: Duration = Duration::from_millis(1500);
/// Buttons the guided test asks for.
const BUTTONS: [&str; 6] = [
    "the front DPI button (left edge, next to the left click, nearer the cable)",
    "the back DPI button (right behind the front one)",
    "G9 (on top, behind the wheel and the wheel-mode button)",
    "the sniper button (thumb side, furthest forward)",
    "the front side button (thumb, Forward in a browser)",
    "the back side button (thumb, Back in a browser)",
];
const PRESS_TIMEOUT: Duration = Duration::from_secs(20);
/// Keeps listening after the first report, to catch the release too.
const PRESS_TAIL: Duration = Duration::from_millis(1200);

const WATCH_TIME: Duration = Duration::from_secs(120);

fn main() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        None => info(),
        Some("test") => test(),
        Some("buttons") => buttons(),
        Some("watch") => watch(),
        Some(other) => bail!("Unknown command '{other}'. Use test, buttons, watch or nothing."),
    }
}

fn g502() -> Result<UsbId> {
    Model::by_id("g502-hero").map(Model::usb).context("The G502 HERO's file is missing")
}

fn info() -> Result<()> {
    println!("USB collections:");
    let usb = g502()?;
    let api = hidapi::HidApi::new()?;
    for d in api.device_list().filter(|d| d.vendor_id() == usb.vendor && d.product_id() == usb.product) {
        println!("  interface {} usage {:04x}:{:04x}", d.interface_number(), d.usage_page(), d.usage());
    }
    let mouse = G502::open(g502()?)?;
    println!("DPI range:  {:?}", mouse.dpi_range()?);
    println!("DPI now:    {}", mouse.dpi()?);
    println!("Mode:       {:?}", mouse.mode()?);
    println!("Stage:      {:?}", mouse.current_stage());
    let memory = mouse.memory_info()?;
    println!("Memory:     {memory:?}");
    let sector = mouse.current_profile_sector()?;
    println!("Profile:    sector {sector:#06x}");
    if sector != 0 {
        println!("Stored DPI: {:?}", parse_onboard_dpi(&mouse.read_sector(sector, memory.sector_size)?));
    }
    Ok(())
}

/// Tries DPI changes in the mouse's current mode, then in the other one.
fn test() -> Result<()> {
    let mouse = G502::open(g502()?)?;
    let (mode, dpi) = (mouse.mode()?, mouse.dpi()?);
    println!("Before: {dpi} DPI, {mode:?} mode");
    let other = if mode == Mode::Onboard { Mode::Host } else { Mode::Onboard };
    let current_mode = try_dpis(&mouse);
    let other_mode = mouse.set_mode(other).and_then(|()| try_dpis(&mouse));
    // Put everything back whatever happened above.
    let mode_back = mouse.set_mode(mode);
    let dpi_back = mouse.set_dpi(dpi);
    println!("{mode:?} mode: {}", outcome(&current_mode));
    println!("{other:?} mode: {}", outcome(&other_mode));
    let (mode_now, dpi_now) = (mouse.mode()?, mouse.dpi()?);
    println!("After:  {dpi_now} DPI, {mode_now:?} mode");
    if (mode_now, dpi_now) != (mode, dpi) {
        bail!("Not restored ({mode_back:?}, {dpi_back:?}). Unplug the mouse and plug it back in.");
    }
    Ok(())
}

fn try_dpis(mouse: &G502) -> Result<()> {
    for dpi in TEST_DPIS {
        let start = Instant::now();
        mouse.set_dpi(dpi)?;
        let took = start.elapsed();
        let now = mouse.dpi()?;
        println!("  asked for {dpi}, mouse says {now} (took {took:.1?})");
        if now != dpi {
            bail!("the mouse stayed at {now} DPI");
        }
        sleep(TEST_HOLD);
    }
    Ok(())
}

fn outcome(result: &Result<()>) -> String {
    match result {
        Ok(()) => "DPI changes work".into(),
        Err(e) => format!("failed, {e:#}"),
    }
}

/// Prints raw reports without changing the mode, so it shows what the running app gets.
fn watch() -> Result<()> {
    let mouse = G502::open(g502()?)?;
    let mode = mouse.mode()?;
    println!("{mode:?} mode, {} DPI. Listening for {} seconds.", mouse.dpi()?, WATCH_TIME.as_secs());
    // In host mode the app has turned the spy on already.
    if mode == Mode::Onboard {
        mouse.set_button_spy(true)?;
    }
    let end = Instant::now() + WATCH_TIME;
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        let report = mouse.next_report(left)?;
        if !report.is_empty() {
            println!("  {report:02x?} {:x?}", mouse.parse_event(&report));
        }
    }
    if mode == Mode::Onboard {
        mouse.set_button_spy(false)?;
    }
    println!("Done.");
    Ok(())
}

/// Asks for each button in both modes, and shows what arrives.
fn buttons() -> Result<()> {
    let mouse = G502::open(g502()?)?;
    let (mode, stage, dpi) = (mouse.mode()?, mouse.current_stage(), mouse.dpi()?);
    println!("Before: {dpi} DPI, {mode:?} mode, stage {stage:?}");
    println!("If you stop this test early, unplug the mouse and plug it back in.");
    println!("This takes about two minutes. Press Enter to start.");
    std::io::stdin().read_line(&mut String::new())?;
    let result = [Mode::Onboard, Mode::Host].into_iter().try_for_each(|m| ask_buttons(&mouse, m));
    // Put everything back whatever happened above. The stage goes before the DPI: it loads its own.
    let _ = mouse.set_button_spy(false);
    mouse.set_mode(mode)?;
    if let (Mode::Onboard, Ok(stage)) = (mode, stage) {
        mouse.set_stage(stage)?;
    }
    mouse.set_dpi(dpi)?;
    println!("\nAfter:  {} DPI, {:?} mode, stage {:?}", mouse.dpi()?, mouse.mode()?, mouse.current_stage());
    println!("All done, thank you. You can close this window.");
    result
}

fn ask_buttons(mouse: &G502, mode: Mode) -> Result<()> {
    mouse.set_mode(mode)?;
    mouse.set_button_spy(true)?;
    println!("\n=== {mode:?} mode, {} DPI ===", mouse.dpi()?);
    for button in BUTTONS {
        println!("Press and release {button}");
        let mut end = Instant::now() + PRESS_TIMEOUT;
        let mut heard = false;
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            if let Some(event) = mouse.next_event(left)? {
                println!("    {event:x?}");
                if !heard {
                    heard = true;
                    end = Instant::now() + PRESS_TAIL;
                }
            }
        }
        println!("    {}, now {} DPI", if heard { "ok" } else { "nothing arrived" }, mouse.dpi()?);
    }
    println!("Do left click, right click, the wheel and both side buttons still work as usual? Type y or n, then Enter:");
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    println!("    answer: {}", answer.trim());
    Ok(())
}
