# DPI Switcher

DPI profiles for gaming mice, as a replacement for the makers' own apps: a tray app with global hotkeys, and a
command-line tool. Both share one profiles file. Windows only.

| Mouse | USB | DPI | Notes |
| --- | --- | --- | --- |
| **Deltaco Gaming DM220** (wireless) | `248A:5B2F` | 200-2400 and 3000-4800, steps of 100 | battery level; stages stay in the mouse |
| **Logitech G502 HERO** (wired) | `046D:C08B` | 100-25600, steps of 50 | G9 can switch to the next profile |

The app uses whichever is plugged in, and the wired one if both are. More mice can be [added with a file](#adding-a-mouse).

![Profile editor (dark)](docs/screenshots/editor-dark.png)

| Light theme | General settings |
| --- | --- |
| ![Profile editor (light)](docs/screenshots/editor-light.png) | ![General settings](docs/screenshots/general-dark.png) |

The popup when a profile is switched (bottom of the screen, also over games):

![Profile switch popup](docs/screenshots/popup-switch.png)

## Download

Get the installer `DPI.Switcher_*_x64-setup.exe` (tray app) or `dpi-switcher.exe` (command line) from the
[latest release](https://github.com/sysoutch/deltaco_mouse_software/releases/latest).
Close Deltaco's own app or G HUB first: they talk to the mouse too.

The app was called DM220 up to version 0.2. The installer replaces that version and keeps your profiles and settings.

## Tray app (`app/`, Tauri 2)

- Tray icon in the active profile's colour (red dot when the mouse is missing). Click: profile menu with
  hotkeys, battery, "Next profile", "Start with Windows". Double-click: the editor window.
- Global hotkeys per profile (`Ctrl+Alt+1`, `Ctrl+Alt+2`, ... by default) and one "next profile" hotkey
  (`Ctrl+Alt+0`). They work in games too. New DPI values take effect at once, no DPI-button press needed, and the mouse stays on the stage it is on.
- A small card at the bottom of the screen shows the new stages on a profile switch, and the new DPI with
  its stage when you press the mouse's DPI button. The editor marks the stage the mouse is on.
- **Hold to aim** (per profile): while you hold the right mouse button (or a side button) the mouse runs at
  a separate aim DPI, and goes back to the stage it was on when you let go. The click still reaches the game.
  CLI: `dpi-switcher aim <profile> <dpi|off> [right|back|forward]`; the tray app does the switching.
- Editor: name, 1-5 stages with sliders or typed DPI (snaps to valid values), hotkey recorder with conflict
  checks, duplicate, delete, `Ctrl+S`. General: next hotkey, popup on/off + preview, start with Windows,
  System/Dark/Light theme, mouse status.
- **Find my DPI**: a test that finds your speed and makes profiles from it, see below.
- Closing the window keeps it in the tray; Quit is in the tray menu. Starting it again shows the window.
- Edits made with the CLI show up in the app within a second.

The UI (`app/ui`) is TypeScript and SCSS, bundled by Vite; building needs Node 20 or newer. `cargo tauri`
runs the UI build itself (`npm run build`: typecheck, then Vite into `app/ui/dist`).

```powershell
cd app\ui; npm ci; cd ..  # once: UI packages
cargo tauri build          # installer: target\release\bundle\nsis\DPI Switcher_*_x64-setup.exe
cargo tauri dev            # run from source with UI hot reload (Vite on port 1420)
```

UI layout: `src/main.ts` (settings window) and `src/popup.ts` (switch popup), views in `src/views`, shared
types for the Rust snapshot in `src/types.ts`. Styles: `styles/app.scss` and `styles/popup.scss` pull in the
partials; colours, sizes and themes are SCSS maps in `styles/_tokens.scss`, emitted as CSS variables.

App settings live next to the profiles in `%APPDATA%\dpi-switcher\app.toml`. Set `DPI_SWITCHER_CONFIG_DIR` to keep both
somewhere else (a portable setup, or a separate set of profiles; the screenshots use one).

### Find my DPI

Click **Find my DPI** at the bottom left and choose what you use the mouse for. The work test and the shooting test take
about four minutes each. The app picks your two best speeds; try both and choose one, or take the average. Each profile
gets that speed, a slower one and a faster one.

For a certain game the app needs to know how fast you turn in it. Type your in-game sensitivity (Counter-Strike 2,
Valorant, Apex Legends and Overwatch 2), or let the app measure one full turn, which works for any game where you can
turn all the way around. After that, only the DPI changes and the game's settings stay as they are.

### Releases

Push a tag `v<version>` (matching `version` in `app/tauri.conf.json`) and the `Release` workflow builds the
installer and `dpi-switcher.exe` on GitHub and publishes them as a release:

```powershell
git tag v0.3.0
git push origin v0.3.0
```

## Command line

```powershell
cargo install --path .
```

## Use

```powershell
dpi-switcher status                          # firmware, battery, active profile
dpi-switcher list                            # saved profiles (* = active)
dpi-switcher save aim 400 800 1200 --apply   # save a profile (1-5 stages) and write it
dpi-switcher apply factory                   # write a saved profile
dpi-switcher next                            # cycle to the next profile (bind it to a hotkey)
dpi-switcher set 800 1600 3200               # write stages without saving
dpi-switcher delete aim
dpi-switcher dpis                            # the DPI values each mouse supports
dpi-switcher mice                            # supported mice, and where to add files for more
```

Stages are in DPI-button order. With fewer than 5 values, the remaining stages are switched off.
Profiles live in `%APPDATA%\dpi-switcher\profiles.toml` and can be edited by hand (`hotkey = "Ctrl+Alt+3"` per
profile, `next_hotkey` at the top; an empty string means no hotkey). `color` is the app's colour slot.

All mice share the same profiles. "Next profile" skips those with a DPI the plugged-in mouse does not have.

## Adding a mouse

Every mouse is one TOML file. The built-in ones are in [`mice`](mice). To add one without building the app, put its file
in `%APPDATA%\dpi-switcher\mice` and restart the app; `dpi-switcher mice` lists what was found and says what is wrong with a file that
could not be used. A file with the `id` of a built-in mouse replaces it.

```toml
id = "my-mouse"
name = "My Mouse"
driver = "logitech-hidpp"
usb = { vendor = 0x046D, product = 0x1234 }
stage_button_text = "The two DPI buttons step up and down through these."

[[dpi]]                 # one block per range, lowest first
min = 100
max = 25600
step = 50

[buttons]               # bits in the mouse's button report
dpi_up = 0x80
dpi_down = 0x40
```

Optional: `wireless`, `stage_leds`, `profile_button_text` together with `buttons.next_profile`.

`driver` is the code that talks to the mouse, so a file alone is only enough for a mouse that works like one of these:

| Driver | For |
| --- | --- |
| `deltaco` | mice with the DM220's receiver protocol |
| `logitech-hidpp` | wired Logitech gaming mice with HID++ 2.0 and on-board profiles; only tried on the G502 HERO |

Any other mouse needs a new driver in `src` too. To share a mouse, open a pull request that adds its file to `mice` and
to `BUILT_IN` in `src/model.rs`.

## DM220 protocol

Found by logging the official app's `HidD_SetFeature`/`HidD_GetFeature` calls with `tools/hidspy`.

All commands are 33-byte feature reports on the vendor collection (usage page `0xFF00`, report ID `0x0C`):

| Byte | Meaning |
|---|---|
| 0 | `0x0C` report ID |
| 1 | `0x01` |
| 2 | command |
| 3 | `0x00` (status in replies) |
| 4 | sequence number |
| 5.. | payload |

- **Status** `0x20`, no payload. Read the reply with GetFeature: bytes 8-12 = ASCII firmware id (`M8382`), byte 16 = stage/count, byte 18 = battery %.
  Byte 3 = `02` and byte 21 = `00` while the mouse is idle. Bytes past ~22 are sometimes stale buffer contents.
- **Mouse to host**: input report `05 06 01 01 <stage>` on Col03 when the DPI button changes the stage.
- **DPI stages** `0x05`, payload `01 12 <level> <mask> <s1 lo> <s1 hi> ... <s5 lo> <s5 hi>` (`0x12` = 18-byte block).
  `level` = current stage << 4 | stage count (`0x35` = stage 3 of 5); the status reply has the same byte at index 16.
  `mask` bit n enables stage n (`0x1F` = all 5). Each stage code: `dpi/100 - 1` up to 2400, `dpi/100 - 6` from 3000. The high byte is always 0 in the app.
  **The mouse loads a stage's DPI only when its current stage changes.** Writing a new table while staying on the
  same stage changes nothing until the DPI button is pressed. `dpi-switcher` writes twice: once on stage 2, then the real
  table on stage 1, so the new value is in effect at once.

The mouse does not report its stored stages, so `dpi-switcher` remembers the last applied profile itself.

## tools/hidspy

A 32-bit `hid.dll` proxy that logs feature reports to `hidspy.log`, plus `CreateFileW` paths of the receiver's
collections and `ReadFile`/`WriteFile` on them (patched into the exe's import table). To capture another feature:

```powershell
cd tools/hidspy
cargo build --release --target i686-pc-windows-msvc
```

Copy the Deltaco app folder somewhere writable, put the built `hid.dll` next to its exe, run the copy (close the installed one first: it allows only one instance), change a setting, read `hidspy.log`.
