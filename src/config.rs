//! The folder with the profiles, the app's settings and the user's own mouse files.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

const APP_DIR: &str = "dpi-switcher";
/// The app was called DM220 up to version 0.2.
const OLD_APP_DIR: &str = "dm220";
/// Environment variable that moves the folder (a portable setup, or a separate set of profiles for
/// testing), and its name up to version 0.2.
const DIR_ENV: [&str; 2] = ["DPI_SWITCHER_CONFIG_DIR", "DM220_CONFIG_DIR"];

/// `%APPDATA%\dpi-switcher`, unless `DPI_SWITCHER_CONFIG_DIR` is set.
pub fn dir() -> Result<PathBuf> {
    if let Some(dir) = DIR_ENV.iter().filter_map(std::env::var_os).find(|d| !d.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    let base = dirs::config_dir().context("No config folder found")?;
    let dir = base.join(APP_DIR);
    adopt_old(&base.join(OLD_APP_DIR), &dir)?;
    Ok(dir)
}

/// Starts a new folder with a copy of the old one. The old one stays, for whoever goes back.
fn adopt_old(old: &Path, new: &Path) -> Result<()> {
    if new.exists() || !old.is_dir() {
        return Ok(());
    }
    // Renamed into place when complete, so a copy that broke off is never taken for the real one.
    let part = new.with_extension(format!("part{}", std::process::id()));
    let copied = copy_dir(old, &part).and_then(|()| std::fs::rename(&part, new));
    if copied.is_err() {
        // Nothing to report: the copy error below is what matters.
        let _ = std::fs::remove_dir_all(&part);
    }
    // The app and the command line tool may both have tried; one of them is enough.
    if new.exists() { Ok(()) } else { copied.with_context(|| format!("Copying {} to {}", old.display(), new.display())) }
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{create_dir_all, read_to_string, remove_dir_all, write};

    #[test]
    fn the_old_folder_is_copied_once() {
        let base = std::env::temp_dir().join(format!("dpi-switcher-config-{}", std::process::id()));
        let (old, new) = (base.join("old"), base.join("new"));
        adopt_old(&old, &new).unwrap();
        assert!(!new.exists(), "nothing to copy");

        create_dir_all(old.join("mice")).unwrap();
        write(old.join("profiles.toml"), "first").unwrap();
        write(old.join("mice").join("own.toml"), "mouse").unwrap();
        adopt_old(&old, &new).unwrap();
        assert_eq!(read_to_string(new.join("profiles.toml")).unwrap(), "first");
        assert_eq!(read_to_string(new.join("mice").join("own.toml")).unwrap(), "mouse");

        write(old.join("profiles.toml"), "later").unwrap();
        adopt_old(&old, &new).unwrap();
        assert_eq!(read_to_string(new.join("profiles.toml")).unwrap(), "first");
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 2, "no leftovers");
        remove_dir_all(&base).unwrap();
    }
}
