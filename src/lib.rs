//! Shared core for the DM220 tools: the receiver protocol, HID access and saved profiles.
//! Used by the `dm220` CLI and the desktop app in `app/`.
//!
//! `model` knows the supported mice from the files in `mice/`; `mouse` opens whichever is plugged
//! in. The drivers are `device` and `protocol` (DM220) and `g502` and `hidpp` (Logitech).

pub mod device;
pub mod g502;
pub mod hidpp;
pub mod model;
pub mod mouse;
pub mod profiles;
pub mod protocol;
