// Sidebar: brand, receiver status, profile list and the General entry.
import { icon, batteryIcon, LOGO } from "../icons";
import { escapeHtml } from "../hotkey";
import { stagesText } from "../dpi";
import { ui, FINDER, GENERAL } from "../state";
import type { ProfileView, ReceiverInfo } from "../types";

function receiverHtml(r: ReceiverInfo): string {
  if (!r.connected) {
    return `
      <span class="status-dot off"></span>
      <div class="receiver-text">
        <div class="receiver-title">Mouse not found</div>
        <div class="receiver-sub" title="${escapeHtml(r.error ?? "")}">Plug in the mouse or its receiver</div>
      </div>
      <button class="btn btn-ghost icon-btn" data-action="refresh" title="Look for the mouse again">${icon("refresh", "icon-sm")}</button>`;
  }
  const battery =
    r.battery == null ? "" : `<span class="battery" title="Mouse battery">${batteryIcon(r.battery)}${r.battery}%</span>`;
  return `
    <span class="status-dot"></span>
    <div class="receiver-text">
      <div class="receiver-title">Connected</div>
      <div class="receiver-sub">${escapeHtml(ui.snap.mouse.name)}</div>
    </div>
    ${battery}`;
}

function itemHtml(p: ProfileView): string {
  const selected = ui.view === "profile" && ui.draft?.originalName === p.name;
  const active = ui.snap.active === p.name;
  const check = active ? `<span class="active-mark" title="Currently on the mouse">${icon("check", "icon-sm")}</span>` : "";
  return `
    <button class="profile-item" data-profile="${escapeHtml(p.name)}" aria-current="${selected}" style="--item-color:${p.color}">
      <span class="swatch"></span>
      <span class="profile-name"><span class="name-text" title="${escapeHtml(p.name)}">${escapeHtml(p.name)}</span>${check}</span>
      <span class="profile-keys">${p.hotkey ? `<kbd title="Hotkey">${escapeHtml(p.hotkey)}</kbd>` : ""}</span>
      <span class="profile-stages">${stagesText(p.stages)}</span>
    </button>`;
}

export function render(root: HTMLElement): void {
  const { snap } = ui;
  const unsaved = ui.view === "profile" && ui.draft && !ui.draft.originalName ? ui.draft : null;
  const newItem = unsaved
    ? `<button class="profile-item" aria-current="true" style="--item-color:var(--text-3)">
         <span class="swatch"></span>
         <span class="profile-name"><span class="name-text">${escapeHtml(unsaved.name || "New profile")}</span></span><span></span>
         <span class="profile-stages">Not saved yet</span></button>`
    : "";
  const list =
    snap.profiles.length || unsaved
      ? snap.profiles.map(itemHtml).join("") + newItem
      : `<div class="list-empty">No profiles yet.</div>`;
  root.innerHTML = `
    <div class="brand">${LOGO}<div><div class="brand-name">DPI Switcher</div><div class="brand-sub">Sensitivity profiles</div></div></div>
    <div class="receiver">${receiverHtml(snap.receiver)}</div>
    <div class="list-head"><span>Profiles</span>
      <button class="btn btn-ghost icon-btn" data-action="new" title="New profile">${icon("plus")}</button></div>
    <nav class="profile-list">${list}</nav>
    <div class="sidebar-foot">
      <button class="nav-item" data-view="${FINDER}" aria-current="${ui.view === FINDER}">${icon("crosshair")}Find my DPI</button>
      <button class="nav-item" data-view="${GENERAL}" aria-current="${ui.view === GENERAL}">${icon("settings")}General</button>
    </div>`;
}
