// General settings: next-profile hotkey, popup, autostart, theme, mouse details, files.
import { icon, batteryIcon } from "../icons";
import { escapeHtml } from "../hotkey";
import * as recorder from "../recorder";
import { ui } from "../state";
import type { Theme } from "../types";

const THEMES: ReadonlyArray<readonly [Theme, string]> = [
  ["system", "System"],
  ["dark", "Dark"],
  ["light", "Light"],
];

function toggle(id: string, on: boolean, label: string): string {
  return `<button class="toggle" id="${id}" role="switch" aria-checked="${on}" aria-label="${label}"></button>`;
}

export function render(root: HTMLElement): void {
  const s = ui.snap;
  const r = s.receiver;
  const themes = THEMES.map(
    ([v, l]) => `<button data-theme-choice="${v}" aria-pressed="${s.settings.theme === v}">${l}</button>`,
  ).join("");
  const hasProfiles = s.profiles.length > 0;
  const status = r.connected
    ? `<span class="pill pill-success"><span class="dot"></span>Connected</span>`
    : `<span class="pill pill-danger"><span class="dot"></span>Not found</span>`;
  const battery = r.battery != null ? `<span class="battery">${batteryIcon(r.battery)}</span> ${r.battery}%` : "–";
  const wirelessFacts = s.mouse.wireless
    ? `<div class="fact"><div class="fact-label">Battery</div><div class="fact-value">${battery}</div></div>
       <div class="fact"><div class="fact-label">Firmware</div><div class="fact-value">${escapeHtml(r.firmware ?? "–")}</div></div>`
    : "";
  const profileButton = s.mouse.profile_button_text
    ? `<div class="row">
          <div class="row-text"><div class="row-title">Next profile with the mouse</div>
            <div class="row-desc">${escapeHtml(s.mouse.profile_button_text)}</div></div>
          ${toggle("profile-button", s.settings.profile_button, "Next profile with the mouse")}
        </div>`
    : "";
  root.innerHTML = `
    <div class="view">
      <h1 class="view-title">General</h1>
      <section class="card">
        <div class="card-head"><div><h2>Switching</h2><p class="hint">How profiles change while you play.</p></div></div>
        <div class="row">
          <div class="row-text"><div class="row-title">Next profile hotkey</div>
            <div class="row-desc">Steps through all profiles in order, then starts over.</div></div>
          <div>${recorder.fieldHtml("next-hotkey", s.next_hotkey, s.next_hotkey_error)}</div>
        </div>
        ${profileButton}
        <div class="row">
          <div class="row-text"><div class="row-title">Show popup when switching</div>
            <div class="row-desc">A short card at the bottom of the screen when you switch profile or press the DPI button.</div></div>
          <div class="row-actions">
            <button class="btn btn-ghost" data-action="preview" ${hasProfiles ? "" : "disabled"}>${icon("eye", "icon-sm")}Preview</button>
            ${toggle("show-popup", s.settings.show_popup, "Show popup when switching")}
          </div>
        </div>
      </section>
      <section class="card">
        <div class="card-head"><div><h2>App</h2></div></div>
        <div class="row">
          <div class="row-text"><div class="row-title">Start with Windows</div>
            <div class="row-desc">Starts quietly in the tray so hotkeys work right away.</div></div>
          ${toggle("autostart", s.autostart, "Start with Windows")}
        </div>
        <div class="row">
          <div class="row-text"><div class="row-title">Theme</div></div>
          <div class="segmented" role="group" aria-label="Theme">${themes}</div>
        </div>
        <div class="row">
          <div class="row-text"><div class="row-title">Profiles file</div>
            <div class="path" title="${escapeHtml(s.profiles_path)}">${escapeHtml(s.profiles_path)}</div>
            <div class="row-desc">Shared with the <code>dpi-switcher</code> command line tool. Edits there show up here.</div></div>
          <button class="btn btn-outline" data-action="open-file">${icon("folder", "icon-sm")}Show file</button>
        </div>
      </section>
      <section class="card">
        <div class="card-head">
          <div><h2>Mouse</h2><p class="hint">${escapeHtml(s.mouse.name)}${s.mouse.wireless ? ". Battery is read every 30 seconds." : ""}</p></div>
          <button class="btn btn-outline" data-action="refresh">${icon("refresh", "icon-sm")}Refresh</button>
        </div>
        <div class="facts">
          <div class="fact"><div class="fact-label">Status</div><div class="fact-value">${status}</div></div>
          ${wirelessFacts}
        </div>
      </section>
    </div>`;
}
