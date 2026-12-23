//! dpi-switcher: set DPI stages and switch sensitivity profiles on a supported mouse, without the
//! maker's own software.

use anyhow::{Result, anyhow};
use clap::{Parser, Subcommand};
use dpi_switcher::model::Model;
use dpi_switcher::mouse::Mouse;
use dpi_switcher::profiles::{Aim, Profile, Store};
use dpi_switcher::protocol;

#[derive(Parser)]
#[command(version, about = "DPI profiles for gaming mice (see `dpi-switcher mice`)")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show the mouse, its battery and firmware if it reports them, and the active profile.
    Status,
    /// List saved profiles.
    List,
    /// Write a saved profile to the mouse.
    Apply { name: String },
    /// Write the next saved profile (alphabetical, wraps around). Handy on a hotkey.
    Next,
    /// Save a profile: 1 to 5 DPI values, in DPI-button order. Fewer than 5 disables the rest.
    Save {
        name: String,
        #[arg(required = true, num_args = 1..=protocol::STAGE_COUNT)]
        dpi: Vec<u32>,
        /// Also write it to the mouse right away.
        #[arg(long)]
        apply: bool,
    },
    /// Set a profile's hold-to-aim DPI (the tray app switches to it while the button is held),
    /// or `off` to remove it.
    Aim {
        name: String,
        /// DPI while held, or `off`.
        dpi: String,
        /// Button to hold: right, back or forward.
        #[arg(default_value = "right")]
        button: String,
    },
    /// Delete a saved profile.
    Delete { name: String },
    /// Write DPI stages directly without saving a profile.
    Set {
        #[arg(required = true, num_args = 1..=protocol::STAGE_COUNT)]
        dpi: Vec<u32>,
    },
    /// Print the DPI values each mouse supports.
    Dpis,
    /// List the supported mice and where to add files for more.
    Mice,
}

fn main() {
    if let Err(e) = run(Cli::parse()) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Status => {
            let mut mouse = Mouse::open()?;
            let status = mouse.status()?;
            let store = Store::load()?;
            println!("Mouse:          {}", mouse.model().name());
            if let Some(firmware) = status.firmware {
                println!("Firmware:       {firmware}");
            }
            if let Some(battery) = status.battery_percent {
                println!("Battery:        {battery}%");
            }
            match &store.active {
                Some(name) => println!("Active profile: {name} {}", stages_text(&store.get(name)?.stages)),
                None => println!("Active profile: none set by this tool yet"),
            }
        }
        Command::List => {
            let store = Store::load()?;
            for name in store.names_sorted() {
                let profile = &store.profiles[&name];
                let marker = if store.active.as_deref() == Some(name.as_str()) { "*" } else { " " };
                let key = profile.hotkey.as_deref().unwrap_or("");
                let aim = profile.aim.map(|a| format!("  aim {} ({:?})", a.dpi, a.button)).unwrap_or_default();
                println!("{marker} {name:<16} {:<40} {key}{aim}", stages_text(&profile.stages));
            }
            println!("\nSaved in {}", Store::path()?.display());
        }
        Command::Apply { name } => {
            let mut store = Store::load()?;
            apply(&mut store, &name)?;
        }
        Command::Next => {
            let mut store = Store::load()?;
            if store.profiles.is_empty() {
                return Err(anyhow!("No profiles saved yet. Use `dpi-switcher save`."));
            }
            let model = Mouse::open()?.model();
            let next = store.next_name(model).ok_or_else(|| anyhow!("No profile fits the {}.", model.name()))?;
            apply(&mut store, &next)?;
        }
        Command::Save { name, dpi, apply: write_now } => {
            let mut store = Store::load()?;
            // Re-saving an existing profile keeps its hotkey and colour.
            let exists = store.profiles.contains_key(&name);
            let old = store.profiles.get(&name);
            let (hotkey, aim) = (old.and_then(|p| p.hotkey.clone()), old.and_then(|p| p.aim));
            store.upsert(exists.then_some(name.as_str()), &name, Profile { hotkey, aim, ..Profile::new(dpi) })?;
            store.fill_missing_hotkeys();
            store.save()?;
            println!("Saved '{name}'.");
            if write_now {
                apply(&mut store, &name)?;
            }
        }
        Command::Aim { name, dpi, button } => {
            let mut store = Store::load()?;
            let mut profile = store.get(&name)?.clone();
            profile.aim = if dpi.eq_ignore_ascii_case("off") {
                None
            } else {
                let dpi = dpi.parse().map_err(|_| anyhow!("Give a DPI value or `off`, not '{dpi}'."))?;
                Some(Aim { dpi, button: button.parse().map_err(anyhow::Error::msg)? })
            };
            store.upsert(Some(&name), &name, profile.clone())?;
            store.save()?;
            match profile.aim {
                Some(a) => println!("'{name}': hold {:?} for {} DPI (the tray app does the switching).", a.button, a.dpi),
                None => println!("'{name}': aim DPI off."),
            }
        }
        Command::Delete { name } => {
            let mut store = Store::load()?;
            store.remove(&name)?;
            store.save()?;
            println!("Deleted '{name}'.");
        }
        Command::Set { dpi } => {
            let mut mouse = Mouse::open()?;
            mouse.model().check(&Profile::new(dpi.clone()))?;
            let stage = current_stage(&mut mouse);
            mouse.set_dpi_stages(&dpi, stage)?;
            let mut store = Store::load()?;
            store.active = None;
            store.save()?;
            println!("Mouse set to {}", stages_text(&dpi));
        }
        Command::Dpis => {
            for model in Model::all() {
                println!("{}: {}", model.name(), model.dpi_text());
            }
        }
        Command::Mice => {
            for model in Model::all() {
                let usb = model.usb();
                println!("{:<20} {:04X}:{:04X}  {}", model.name(), usb.vendor, usb.product, model.dpi_text());
            }
            for problem in Model::problems() {
                println!("\nNot used: {problem}");
            }
            println!("\nFiles for more mice go in {}", Model::user_dir()?.display());
        }
    }
    Ok(())
}

fn apply(store: &mut Store, name: &str) -> Result<()> {
    let profile = store.get(name)?.clone();
    let mut mouse = Mouse::open()?;
    mouse.model().check(&profile)?;
    let stage = current_stage(&mut mouse);
    mouse.set_dpi_stages(&profile.stages, stage)?;
    store.active = Some(name.to_string());
    store.save()?;
    println!("Applied '{name}': {}", stages_text(&profile.stages));
    Ok(())
}

/// Stage to keep the mouse on: the one it reports, else stage 1.
fn current_stage(mouse: &mut Mouse) -> usize {
    mouse.status().ok().and_then(|s| s.stage).map_or(1, usize::from)
}

fn stages_text(stages: &[u32]) -> String {
    let parts: Vec<String> = stages.iter().map(|d| d.to_string()).collect();
    format!("[{}] DPI", parts.join(" / "))
}
