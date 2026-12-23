// Profile editor: name, DPI stages, hotkey, hold to aim. Edits go into the draft and update the
// page in place, so typing never loses focus; only structural changes re-render.
import { icon } from "../icons";
import { escapeHtml } from "../hotkey";
import { nearestValid, sliderStops, indexOf, fillPercent } from "../dpi";
import { $, $all, $maybe } from "../dom";
import * as recorder from "../recorder";
import { ui, draft, isDirty, savedProfile, AIM_BUTTONS } from "../state";

/** The small text under a stage that is in use by the profile. */
function stageNote(i: number): string {
  const led = ui.snap.mouse.stage_leds[i];
  return led ? `${led} LED` : "";
}

function stageRow(i: number): string {
  const d = draft();
  const stops = sliderStops(ui.snap.valid_dpis);
  const off = i >= d.count;
  const dpi = d.stages[i];
  // The stage the mouse is on right now (DPI button or last switch), for the profile on the mouse.
  const current = !off && !!d.originalName && ui.snap.active === d.originalName && ui.snap.current_stage === i + 1;
  const sub = off ? "Off" : current ? "In use now" : escapeHtml(stageNote(i));
  const disabled = off ? "disabled" : "";
  return `
    <div class="stage ${off ? "off" : ""} ${current ? "current" : ""}" data-stage="${i}" style="--led:var(--led-${i + 1})">
      <span class="led" title="${escapeHtml(stageNote(i) && `${stageNote(i)} on the mouse`)}"></span>
      <span class="stage-label">Stage ${i + 1}<small>${sub}</small></span>
      <input class="slider" type="range" min="0" max="${stops.length - 1}" step="1" value="${indexOf(stops, dpi)}"
        style="--fill:${fillPercent(stops, dpi)}%" data-i="${i}" ${disabled} aria-label="Stage ${i + 1} DPI">
      <label class="dpi-field">
        <input class="input dpi-input" type="number" inputmode="numeric" value="${dpi}" data-i="${i}" ${disabled}
          aria-label="Stage ${i + 1} DPI value"><span class="unit">DPI</span>
      </label>
    </div>`;
}

function aimCard(): string {
  const d = draft();
  const stops = sliderStops(ui.snap.valid_dpis);
  const buttons = AIM_BUTTONS.map(
    ([v, l]) => `<button data-aim-button="${v}" aria-pressed="${d.aimButton === v}">${l}</button>`,
  ).join("");
  const body = d.aimOn
    ? `
      <div class="stage aim-row">
        <span class="aim-mark">${icon("crosshair", "icon-sm")}</span>
        <span class="stage-label">Aim<small>While held</small></span>
        <input class="slider" id="aim-slider" type="range" min="0" max="${stops.length - 1}" step="1" value="${indexOf(stops, d.aimDpi)}"
          style="--fill:${fillPercent(stops, d.aimDpi)}%" aria-label="Aim DPI">
        <label class="dpi-field">
          <input class="input" id="aim-input" type="number" inputmode="numeric" value="${d.aimDpi}" aria-label="Aim DPI value"><span class="unit">DPI</span>
        </label>
      </div>
      <div id="aim-msg"></div>
      <div class="row aim-button-row">
        <div class="row-text"><div class="row-title">Button to hold</div>
          <div class="row-desc">The click still reaches the game as usual.</div></div>
        <div class="segmented" role="group" aria-label="Button to hold">${buttons}</div>
      </div>`
    : "";
  return `
    <section class="card">
      <div class="card-head">
        <div><h2>Hold to aim</h2><p class="hint">A different DPI while you hold a mouse button, for steady aim in shooters.
          Letting go returns to the stage you were on. Works while this profile is on the mouse.</p></div>
        <button class="toggle" id="aim-toggle" role="switch" aria-checked="${d.aimOn}" aria-label="Hold to aim"></button>
      </div>
      ${body}
    </section>`;
}

/** Points a slider and its number field at `dpi`, leaving the field alone while it is typed in. */
function showDpi(slider: HTMLInputElement, field: HTMLInputElement, dpi: number): void {
  const stops = sliderStops(ui.snap.valid_dpis);
  slider.value = String(indexOf(stops, dpi));
  slider.style.setProperty("--fill", `${fillPercent(stops, dpi)}%`);
  if (document.activeElement !== field) field.value = String(dpi);
}

/** Snaps a typed value to one the sensor supports; returns the value, or null if not a number. */
function snapTyped(raw: string): { typed: number; snapped: number } | null {
  const typed = Math.round(Number(raw));
  if (!Number.isFinite(typed) || raw === "") return null;
  return { typed, snapped: nearestValid(ui.snap.valid_dpis, typed) };
}

function snapNote(typed: number, snapped: number, detail: string): string {
  return snapped !== typed
    ? `<div class="field-note">${icon("info", "icon-sm")}${typed} DPI is not available on this sensor${detail}. Using ${snapped}.</div>`
    : "";
}

/** Moves the aim slider and field to `dpi`. */
export function setAim(root: HTMLElement, dpi: number): void {
  draft().aimDpi = dpi;
  showDpi($<HTMLInputElement>(root, "#aim-slider"), $<HTMLInputElement>(root, "#aim-input"), dpi);
}

export function commitAimTyped(root: HTMLElement, raw: string): void {
  const field = $<HTMLInputElement>(root, "#aim-input");
  const result = snapTyped(raw);
  if (!result) {
    field.value = String(draft().aimDpi);
    return;
  }
  setAim(root, result.snapped);
  field.value = String(result.snapped);
  $(root, "#aim-msg").innerHTML = snapNote(result.typed, result.snapped, "");
}

function headActions(): string {
  const saved = !!draft().originalName;
  const connected = ui.snap.receiver.connected;
  const label = isDirty() ? "Save &amp; apply" : "Apply to mouse";
  // Narrow windows show the short label (CSS picks one).
  const short = isDirty() ? "Save" : "Apply";
  return `
    ${saved ? `<button class="btn btn-ghost icon-btn" data-action="duplicate" title="Duplicate profile">${icon("copy")}</button>` : ""}
    <button class="btn btn-ghost icon-btn danger" data-action="delete" title="${saved ? "Delete profile" : "Discard new profile"}">${icon("trash")}</button>
    <button class="btn btn-primary" data-action="apply" ${connected ? "" : "disabled"}
      title="${connected ? "Write these stages to the mouse" : "Plug in the mouse to apply"}">
      ${icon("zap", "icon-sm")}<span class="btn-label">${label}</span><span class="btn-label-short">${short}</span></button>`;
}

function activePill(): string {
  const d = draft();
  return d.originalName && ui.snap.active === d.originalName && !isDirty()
    ? `<span class="pill pill-success" title="These stages are on the mouse"><span class="dot"></span><span class="pill-text">Active</span></span>`
    : "";
}

function savebar(): string {
  if (!isDirty()) return "";
  const text = draft().originalName ? "Unsaved changes" : "New profile, not saved yet";
  return `
    <div class="savebar">
      <span class="savebar-text">${text}</span>
      <button class="btn btn-ghost" data-action="discard">${icon("undo", "icon-sm")}Discard</button>
      <button class="btn btn-outline" data-action="save">Save<kbd>Ctrl S</kbd></button>
    </div>`;
}

export function render(root: HTMLElement): void {
  const d = draft();
  const saved = d.originalName ? savedProfile(d.originalName) : null;
  const color = saved ? saved.color : "var(--text-3)";
  const hotkeyError = saved && saved.hotkey === d.hotkey ? saved.hotkey_error : null;
  const counts = Array.from({ length: ui.snap.max_stages }, (_, i) => i + 1)
    .map((n) => `<button data-count="${n}" aria-pressed="${n === d.count}" title="${n} stage${n > 1 ? "s" : ""}">${n}</button>`)
    .join("");
  const banner = ui.snap.receiver.connected
    ? ""
    : `<div class="banner">${icon("plug")}<span class="banner-text"><b>Mouse not found.</b> Profiles still save; plug in the mouse or its receiver to apply them.</span>
         <button class="btn btn-outline" data-action="refresh">${icon("refresh", "icon-sm")}Retry</button></div>`;
  root.innerHTML = `
    <div class="view">
      ${banner}
      <div class="editor-head">
        <span class="swatch" style="--item-color:${color}"></span>
        <input class="name-input" id="name" maxlength="32" value="${escapeHtml(d.name)}" spellcheck="false" aria-label="Profile name">
        <span id="active-pill">${activePill()}</span>
        <div class="head-actions" id="head-actions">${headActions()}</div>
      </div>
      <div id="name-msg"></div>
      <section class="card">
        <div class="card-head">
          <div><h2>DPI stages</h2><p class="hint">${escapeHtml(ui.snap.mouse.stage_button_text)}</p></div>
          <div class="count-control">Stages<div class="segmented" role="group" aria-label="Stages in use">${counts}</div></div>
        </div>
        <div class="stages">${Array.from({ length: ui.snap.max_stages }, (_, i) => stageRow(i)).join("")}</div>
        <div id="dpi-msg"></div>
      </section>
      <section class="card">
        <div class="card-head"><div><h2>Hotkey</h2><p class="hint">Switches to this profile from anywhere, even in a game.</p></div></div>
        ${recorder.fieldHtml("profile-hotkey", d.hotkey, hotkeyError)}
      </section>
      ${aimCard()}
      <div id="savebar-slot">${savebar()}</div>
    </div>`;
}

/** Refreshes the parts that depend on whether the draft differs from the saved profile. */
export function refreshDirty(root: HTMLElement): void {
  const slot = $maybe(root, "#savebar-slot");
  if (!slot) return;
  const wasShown = !!slot.firstElementChild;
  if (wasShown !== isDirty()) slot.innerHTML = savebar();
  $(root, "#head-actions").innerHTML = headActions();
  $(root, "#active-pill").innerHTML = activePill();
}

export function setStage(root: HTMLElement, i: number, dpi: number): void {
  draft().stages[i] = dpi;
  const row = $(root, `.stage[data-stage="${i}"]`);
  showDpi($<HTMLInputElement>(row, ".slider"), $<HTMLInputElement>(row, ".dpi-input"), dpi);
}

/** Snaps a typed value to one the sensor supports and says so if it had to change it. */
export function commitTyped(root: HTMLElement, i: number, raw: string): void {
  const field = $<HTMLInputElement>(root, `.dpi-input[data-i="${i}"]`);
  const result = snapTyped(raw);
  if (!result) {
    setStage(root, i, draft().stages[i]);
    field.value = String(draft().stages[i]);
    return;
  }
  setStage(root, i, result.snapped);
  field.value = String(result.snapped);
  $(root, "#dpi-msg").innerHTML = snapNote(result.typed, result.snapped, ` (it has ${ui.snap.mouse.dpi_text})`);
}

export function setCount(root: HTMLElement, n: number): void {
  draft().count = n;
  for (const b of $all(root, ".segmented [data-count]")) b.setAttribute("aria-pressed", String(Number(b.dataset.count) === n));
  for (const row of $all(root, ".stage[data-stage]")) {
    const i = Number(row.dataset.stage);
    const off = i >= n;
    row.classList.toggle("off", off);
    $(row, ".stage-label small").textContent = off ? "Off" : stageNote(i);
    for (const el of $all<HTMLInputElement>(row, "input")) el.disabled = off;
  }
}
