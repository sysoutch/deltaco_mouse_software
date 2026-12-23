# DPI Switcher

## Overview

A Windows tray app and a command-line tool for DPI profiles and hotkeys. It replaces the makers' own software. The wireless Deltaco DM220 and the wired Logitech G502 HERO are built in; more mice can be added with a file. If several are plugged in, a wired one is used.

Stack: Rust (edition 2024), hidapi, Tauri 2 for the tray app, TypeScript and SCSS built with Vite for its UI. `DPI_SWITCHER_CONFIG_DIR` moves the profiles and settings out of `%APPDATA%\dpi-switcher`.

## How to run

```powershell
cargo test --workspace               # all tests; build the UI first (npm run build in app\ui)
cd app\ui; npm test; cd ..\..         # the DPI finder's maths
cargo test --workspace -- --include-ignored   # also the raw input test, which moves the pointer (Windows; fails if the mouse is touched)
cargo run --example g502             # read the G502's settings, change nothing
cargo run --example g502 test        # change the DPI for a moment and put it back
cargo run --example g502 buttons     # guided: press buttons, see what the mouse reports
cargo run --example g502 watch       # print everything the mouse reports, also while the app runs
cd app\ui; npm ci; cd ..             # once, before building the tray app
cargo tauri dev                      # run the tray app
cargo tauri build                    # build the installer
```

To build the installer on GitHub without publishing it, run the Release workflow by hand with no tag; the installer is attached to the run. Pushing a tag `v<version>` publishes a release. The version is in `app/tauri.conf.json` and `app/Cargo.toml`.

Without the Tauri CLI, `npm run build` in `app\ui` and then `cargo build -p dpi-switcher-app --features tauri/custom-protocol` gives a working `dpi-switcher-app.exe`.

From Linux, the core library and examples cross-compile with `rustup target add x86_64-pc-windows-gnu`, the `gcc-mingw-w64-x86-64` package and `cargo build --example g502 --target x86_64-pc-windows-gnu`.

## Systems

### Mouse models (`mice/*.toml`, `src/model.rs`)

Each model is one file: id, name, USB ids, DPI ranges, button bits, texts for the settings window and the driver to use. The files in `mice/` are built into the program (`BUILT_IN`). Files in `%APPDATA%\dpi-switcher\mice` are read once at start and add models, or replace one with the same id. A file that cannot be used is skipped and listed by `dpi-switcher mice`. The README describes the format.

### Drivers (`src/mouse.rs`)

The CLI and the app use `Mouse`, `MouseEvents` and `Model` and never a specific mouse. `Mouse` finds the first plugged-in model and opens it with its driver: `deltaco` (`device.rs`, `protocol.rs`) or `logitech-hidpp` (`g502.rs`, `hidpp.rs`). A new driver is a variant of `Driver` in `model.rs` and an arm in each `match` in `mouse.rs`.

A profile is saved if any model supports its DPI values, and checked against the plugged-in model when it is applied. "Next profile" skips profiles the mouse cannot use. The app opens the mouse through `actions::open_mouse`, which remembers the model (`last_mouse` in `app.toml`); the button listener and hold to aim switch over when it changes.

### G502 HERO (`src/g502.rs`, `src/hidpp.rs`)

The mouse is USB `046D:C08B` and speaks Logitech's HID++ 2.0. `hidpp.rs` builds and parses messages without touching hardware; `g502.rs` opens the mouse and makes the calls. Feature numbers are looked up on the mouse at start because their indexes differ between firmware versions.

- DPI is feature `0x2201`, profile memory and mode are feature `0x8100`.
- In onboard mode the mouse follows the profile in its own memory. In host mode the PC is in charge.
- In onboard mode the mouse reports stage changes made with its DPI buttons. The button spy, feature `0x8110`, reports every press as a bit mask.
- When a profile is applied, the app switches the mouse to host mode, turns the button spy on and sets the DPI itself. The two DPI buttons (bits `0x80` up, `0x40` down) then step through the profile's stages and stop at the ends.
- G9 (bit `0x100`), the rear button behind the wheel, applies the next profile, like the next-profile hotkey. `profile_button` in `app.toml` turns this off. The wheel-mode button in front of it is mechanical and never reported. While aiming or in the DPI finder, G9 does nothing.
- A G502 found in onboard mode while a profile is active gets the profile again. This covers replugging the mouse.
- Quitting the app or deleting the active profile puts the mouse back in onboard mode. With no active profile the app leaves the mouse alone.
- The CLI only sets the DPI, because nothing would handle the DPI buttons after it exits.
- DPI changes work in both modes. The mouse accepts 100-25600 DPI in steps of 50 and has 11 buttons and 5 stored profiles.
- The module never writes the mouse's memory. DPI and mode changes are lost when the mouse is unplugged.

The message layouts come from the libratbag project (`src/hidpp20.c`) and cvuchener/hidpp.

### DPI finder (`app/ui/src/finder`, `app/src/finder.rs`)

"Find my DPI" tests the user's accuracy at different speeds and makes a profile per use: work, first-person games in general, and any number of games.

- `index.ts` is the wizard, `arena.ts` the full-screen area that runs rounds, `analysis.ts` the maths. `pointTest.ts` (desktop) and `shootTest.ts` (first person, also aiming down sights) are the tests. The wizard and each test are separate files that load when first used, so they cost nothing at start. The tests draw on a 2D canvas; keep it free of 3D libraries.
- Each test tries six speeds twice, in random order and then in reverse, so practice favours none. Every round has the same targets in another order, after three that do not count. The user is not told the speed.
- The score is Fitts' bits per second, with extra time for each miss. A parabola over log2(speed) smooths the scores; the best speed and its better neighbour are offered, and the user takes one or the average. The stages are 75%, 100% and 125% of it.
- The shooting test compares turning speeds, not DPI values: "reference DPI" is the DPI in a game that turns 0.044 degrees per count. One test therefore covers all games, and `dpiForGame` converts it with each game's own degrees per count. That comes from the typed sensitivity (`games.ts`) or from a measured full turn.
- A turn is measured with F8 and `raw_mouse.rs`, which counts the sensor's steps through Windows raw input while the game has focus.
- During the tests the app sets DPI values without saving them. Profile hotkeys, the DPI buttons and hold to aim are off until `finder::end`, which puts the active profile back. Closing the window (`finder::stop`) or quitting (`finder::quit`) ends a test too; `finder-stopped` tells the page, and `try_dpi` refuses to write once no test runs.

To add a game, add its name and yaw (degrees per count at sensitivity 1) to `games.ts`.

### DM220 (`src/device.rs`, `src/protocol.rs`)

The protocol and the `tools/hidspy` logger are described in `README.md`. Unlike the G502, the mouse stores the stages itself, so its DPI button also works without the app.

## How-tos

### Updating the screenshots

The images in `docs/screenshots` are the built UI (`npm run build`, then `npx vite preview` in `app/ui`) opened in Chromium with sample data, so they need neither Windows nor a mouse. Before the page loads, set `window.__TAURI_INTERNALS__` with an `invoke` that returns a `Snapshot` (`app/ui/src/types.ts`) for `get_state`. For `popup.html`, keep the handler passed to `plugin:event|listen` and call it with a `PopupPayload`. On Linux, load Selawik as `Segoe UI`. Sizes are 1180x960 and 420x112 at 2x scale.

## Conventions

- The app is called DPI Switcher; its crate, CLI and `%APPDATA%` folder `dpi-switcher`. "DM220" only means the mouse. Text about the connected mouse uses its name from `Model`.
- Up to 0.2 the app was called DM220. `src/config.rs` copies the old `%APPDATA%\dm220` folder once, and `app/installer/hooks.nsh` removes the old app and takes over "Start with Windows".
- Keep each driver's code in its own modules, and what only differs in values in the mouse's file.

## Gotchas

- `lock()` inside a method chain stays held until the whole statement ends. In `tray::create` that froze the app at start, so read shared state into a variable first.
- `cargo test` never starts the app. On Linux it runs under `xvfb-run`, which is enough to catch a startup freeze without a mouse.
- In host mode the G502 ignores button assignments stored in its memory, such as macros made with G HUB. Each button then sends its plain mouse button.
- If the app crashes, the G502 stays in host mode until it is unplugged or the app starts again.
- On Windows every open handle to the G502 receives every reply, so `G502::call` clears old reports before it sends.
- Browsers may report captured mouse movement in screen pixels instead of counts. `Arena.calibrate` compares it with `raw_mouse` during warm-up targets and corrects the scale.
- A DM220 without an active profile keeps the last DPI the finder tried, because its old stages cannot be read back.
- Sliders are coarser at high DPI when a mouse has many values (`sliderStops` in `app/ui/src/dpi.ts`). Typed values can be any valid DPI.
- HID++ messages are big-endian, but the DPI values in the G502's profile memory are little-endian.
- Windows shows the G502's vendor interface as separate collections per report size. The code uses only the 20-byte one (usage `FF00:0002`).
