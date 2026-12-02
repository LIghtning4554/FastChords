import "./styles/app.css";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import { ChordView } from "./components/ChordView";
import { History } from "./components/History";
import { Keyboard } from "./components/Keyboard";
import { SettingsPanel } from "./components/SettingsPanel";
import { PerfOverlay } from "./components/PerfOverlay";
import { StatusDot } from "./components/StatusDot";
import { type AppEvent, type Analysis, type Settings, appReady, injectMidi, panic, saveSettings, selectDevice, subscribe } from "./ipc";

const FULL_MIN: [number, number] = [640, 420];
const COMPACT_MIN: [number, number] = [160, 80];
const DEFAULT_COMPACT: [number, number] = [420, 170];
const DEFAULT_FULL: [number, number] = [1100, 560];

const $ = <T extends HTMLElement>(sel: string) => document.querySelector(sel) as T;
const app = $("#app");
app.innerHTML = `
  <header class="bar">
    <span id="dot-host"></span>
    <select id="device" title="MIDI input device"></select>
    <span id="status-text" class="muted"></span>
    <span class="spacer"></span>
    <button id="btn-panic" class="btn" title="Clear stuck notes (Esc)">Panic</button>
    <button id="btn-top" class="btn" title="Always on top (Ctrl+T)">Pin</button>
    <button id="btn-compact" class="btn" title="Compact mode (Ctrl+M)">Compact</button>
    <button id="btn-settings" class="btn" title="Settings (Ctrl+,)">Settings</button>
  </header>
  <main id="stage"></main>
  <section id="kb-host"></section>
  <section id="hist-host"></section>
  <div id="panel-host"></div>`;

const win = getCurrentWindow();
let settings: Settings;
let analysis: Analysis | null = null;
let held: number[] = [];
let sustained: number[] = [];
let saveTimer: number | undefined;

const dot = new StatusDot($("#dot-host"));
const view = new ChordView($("#stage"), "hero");
const kb = new Keyboard($("#kb-host"));
const history = new History($("#hist-host"));
const panel = new SettingsPanel($("#panel-host"), () => settings, (p) => commit(p));
const perf = new PerfOverlay(document.body);
const deviceSel = $<HTMLSelectElement>("#device");
const statusText = $("#status-text");

function sounding() {
  return held.length > 0 || (settings.sustain_counts && sustained.length > 0);
}

function redraw() {
  view.setFaded(!sounding());
  kb.update(held, sustained, sounding() && analysis?.best ? analysis.best.root_pc : -1);
}

/** Apply settings to the DOM / window. */
async function apply(prev?: Settings) {
  const r = document.documentElement;
  r.dataset.theme = settings.theme;
  r.dataset.bg = settings.background;
  r.style.setProperty("--fs", String(settings.font_scale));
  document.body.classList.toggle("compact", settings.compact);
  $("#btn-top").classList.toggle("active", settings.always_on_top);
  kb.setRange(settings.keyboard_keys);
  history.setMax(settings.history_len);
  panel.refresh();
  if (analysis) view.render(analysis, settings.show_alternatives);
  redraw();
  if (!prev || prev.always_on_top !== settings.always_on_top) await win.setAlwaysOnTop(settings.always_on_top);
}

function commit(patch: Partial<Settings>) {
  const prev = settings;
  settings = { ...settings, ...patch };
  void apply(prev);
  window.clearTimeout(saveTimer);
  saveTimer = window.setTimeout(() => void saveSettings(settings), 250);
}

async function toggleCompact() {
  const entering = !settings.compact;
  const scale = await win.scaleFactor();
  const cur = (await win.innerSize()).toLogical(scale);
  const ls = (k: string) => JSON.parse(localStorage.getItem(k) ?? "null") as [number, number] | null;
  localStorage.setItem(entering ? "size-full" : "size-compact", JSON.stringify([cur.width, cur.height]));
  const target = (entering ? ls("size-compact") ?? DEFAULT_COMPACT : ls("size-full") ?? DEFAULT_FULL);
  const min = entering ? COMPACT_MIN : FULL_MIN;
  await win.setMinSize(new LogicalSize(...min));
  await win.setSize(new LogicalSize(Math.max(target[0], min[0]), Math.max(target[1], min[1])));
  commit({ compact: entering });
}

function renderDevices(devices: string[]) {
  const want = settings.last_device;
  deviceSel.textContent = "";
  deviceSel.add(new Option("No device", ""));
  for (const d of devices) deviceSel.add(new Option(d, d));
  if (want && !devices.includes(want)) deviceSel.add(new Option(`${want} (unplugged)`, want));
  deviceSel.value = want ?? "";
}

function onEvent(e: AppEvent) {
  switch (e.type) {
    case "notes":
      held = e.held;
      sustained = e.sustained;
      dot.pulse();
      redraw();
      perf.mark("notes", e.t_us);
      break;
    case "chord":
      analysis = e.analysis;
      view.render(e.analysis, settings.show_alternatives);
      if (e.analysis.best) history.push(e.analysis.best);
      redraw();
      perf.mark("chord", e.t_us);
      break;
    case "status":
      dot.set(e.connected, e.connected ? `Connected: ${e.device}` : "Disconnected");
      statusText.textContent = e.error ? e.error : e.connected ? "" : e.device ? "waiting for device…" : "";
      break;
    case "devices":
      renderDevices(e.devices);
      break;
    case "audio":
      panel.setAudioStatus(e);
      perf.setAudio(e);
      break;
    case "vst":
      panel.setVst(e.scanning, e.progress, e.plugins);
      break;
    case "audio_devices":
      panel.setAudioDevices(e.devices);
      break;
  }
}

function bind() {
  deviceSel.onchange = () => {
    settings = { ...settings, last_device: deviceSel.value || null };
    void selectDevice(deviceSel.value || null);
  };
  $("#btn-panic").onclick = () => void panic();
  $("#btn-top").onclick = () => commit({ always_on_top: !settings.always_on_top });
  $("#btn-compact").onclick = () => void toggleCompact();
  $("#btn-settings").onclick = () => panel.toggle(!panel.open);
  window.addEventListener("keydown", (ev) => {
    const ctrl = ev.ctrlKey || ev.metaKey;
    const k = ev.key.toLowerCase();
    if (ev.key === "Escape") {
      if (panel.open) panel.toggle(false);
      else void panic();
    } else if (ctrl && k === "m") void toggleCompact();
    else if (ctrl && k === "t") commit({ always_on_top: !settings.always_on_top });
    else if (ctrl && ev.shiftKey && k === "p") perf.toggle();
    else if (ctrl && k === "l") history.clear();
    else if (ctrl && k === ",") panel.toggle(!panel.open);
    else if (ctrl && (k === "=" || k === "+")) commit({ font_scale: Math.min(3, +(settings.font_scale + 0.1).toFixed(2)) });
    else if (ctrl && k === "-") commit({ font_scale: Math.max(0.5, +(settings.font_scale - 0.1).toFixed(2)) });
    else return;
    ev.preventDefault();
  });
}

async function boot() {
  bind();
  const snap = await subscribe(onEvent);
  settings = snap.settings;
  renderDevices(snap.devices);
  onEvent(snap.status);
  await win.setMinSize(new LogicalSize(...(settings.compact ? COMPACT_MIN : FULL_MIN)));
  await apply();
  // Window is created hidden; show after first paint to avoid a flash.
  requestAnimationFrame(() =>
    requestAnimationFrame(async () => {
      await win.show();
      await appReady();
      void perf.autorun(settings.settle_ms);
    }),
  );
}

// Debug/self-test hook (the Rust command refuses unless built in debug or CHORDLIVE_DEBUG=1).
(window as unknown as Record<string, unknown>).__chordlive = { inject: injectMidi };
void boot();
