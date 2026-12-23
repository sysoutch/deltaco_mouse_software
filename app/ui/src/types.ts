// Shapes of the data the Rust side sends. Keep in step with app/src/state.rs, settings.rs,
// popup.rs and src/profiles.rs (serde field names, so snake_case where Rust has it).

export type Theme = "system" | "dark" | "light";
export type AimButton = "right" | "back" | "forward";

export interface Aim {
  dpi: number;
  button: AimButton;
}

export interface ProfileView {
  name: string;
  stages: number[];
  hotkey: string | null;
  /** CSS colour (#rrggbb) of the profile's palette slot. */
  color: string;
  hotkey_error: string | null;
  aim: Aim | null;
}

export interface ReceiverInfo {
  connected: boolean;
  battery: number | null;
  firmware: string | null;
  error: string | null;
}

/** The mouse that is plugged in, or was last. */
export interface MouseView {
  name: string;
  /** Has a battery and a USB receiver. */
  wireless: boolean;
  /** LED colour it shows for each stage, in stage order; empty if it shows none. */
  stage_leds: string[];
  /** What its profile button does; null if it has none. */
  profile_button_text: string | null;
  /** The DPI values it supports, in words. */
  dpi_text: string;
  /** What the mouse's DPI buttons do with a profile's stages. */
  stage_button_text: string;
}

export interface Settings {
  theme: Theme;
  show_popup: boolean;
  /** The mouse's profile button switches to the next profile. */
  profile_button: boolean;
}

export interface Snapshot {
  profiles: ProfileView[];
  active: string | null;
  /** Stage the mouse is on (1-based), when known. */
  current_stage: number | null;
  next_hotkey: string | null;
  next_hotkey_error: string | null;
  receiver: ReceiverInfo;
  mouse: MouseView;
  settings: Settings;
  autostart: boolean;
  valid_dpis: number[];
  max_stages: number;
  profiles_path: string;
}

export type PopupKind = "applied" | "stage" | "error";

/** Payload of the "popup" event (app/src/popup.rs). */
export interface PopupPayload {
  kind: PopupKind;
  title: string;
  /** Hotkey for "applied", profile name for "stage", message for "error". */
  detail: string;
  stages: number[];
  color: string;
  /** 1-based stage to ring, if any. */
  current: number | null;
}

/** Measuring a full turn in a game (app/src/finder.rs). */
export type TurnUpdate = { state: "started" } | { state: "done"; counts: number } | { state: "failed" };
