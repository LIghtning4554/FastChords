import { open } from "@tauri-apps/plugin-dialog";
import { type AudioDevice, type AudioStatus, type PluginInfo, type Settings, audioRefresh, audioTestTone, vstOpenGui, vstRescan } from "../ipc";

const KEYS = ["C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B", "Cm", "C#m", "Dm", "Ebm", "Em", "Fm", "F#m", "Gm", "G#m", "Am", "Bbm", "Bm"];

type Patch = Partial<Settings>;

export class SettingsPanel {
  readonly root = document.createElement("aside");
  private refreshers: (() => void)[] = [];
  private devSel?: HTMLSelectElement;
  private audioDevices: AudioDevice[] = [];
  private audioStatus = document.createElement("p");
  private vstStatus = document.createElement("p");
  private instSel?: HTMLSelectElement;
  private plugins: PluginInfo[] = [];

  constructor(host: HTMLElement, private get: () => Settings, private change: (p: Patch) => void) {
    this.root.className = "panel hidden";
    const h = document.createElement("h2");
    h.textContent = "Settings";
    this.root.appendChild(h);

    this.select("MIDI channel", ["All", ...Array.from({ length: 16 }, (_, i) => String(i + 1))], (s) => String(s.channel), (v) => ({ channel: +v }),
      ["0", ...Array.from({ length: 16 }, (_, i) => String(i + 1))]);
    this.check("Sustained notes count toward chord", (s) => s.sustain_counts, (v) => ({ sustain_counts: v }));
    this.range("Chord settle time (ms)", 0, 100, 5, (s) => s.settle_ms, (v) => ({ settle_ms: v }));
    this.select("Accidentals", ["Auto", "Sharps", "Flats"], (s) => s.accidentals, (v) => ({ accidentals: v as Settings["accidentals"] }), ["auto", "sharps", "flats"]);
    this.select("Key", ["None", ...KEYS], (s) => s.key ?? "", (v) => ({ key: v || null }), ["", ...KEYS]);
    this.select("Keyboard", ["88 keys", "61 keys", "49 keys"], (s) => String(s.keyboard_keys), (v) => ({ keyboard_keys: +v as Settings["keyboard_keys"] }), ["88", "61", "49"]);
    this.select("Theme", ["Dark", "Light"], (s) => s.theme, (v) => ({ theme: v as Settings["theme"] }), ["dark", "light"]);
    this.select("Background", ["Theme", "Green screen", "Transparent"], (s) => s.background, (v) => ({ background: v as Settings["background"] }), ["theme", "green", "transparent"]);
    this.range("Font size (%)", 50, 200, 10, (s) => Math.round(s.font_scale * 100), (v) => ({ font_scale: v / 100 }));
    this.range("History length", 8, 16, 1, (s) => s.history_len, (v) => ({ history_len: v }));
    this.check("Show alternative names", (s) => s.show_alternatives, (v) => ({ show_alternatives: v }));
    this.check("Always on top", (s) => s.always_on_top, (v) => ({ always_on_top: v }));

    this.section("Sound");
    this.check("Audio output", (s) => s.audio_enabled, (v) => ({ audio_enabled: v }));
    {
      const r = this.row("Output device");
      this.devSel = document.createElement("select");
      this.devSel.onchange = () => this.change({ audio_device: this.devSel!.value || null });
      this.devSel.onfocus = () => void audioRefresh();
      r.appendChild(this.devSel);
      this.refreshers.push(() => this.fillDevices());
    }
    this.select("Buffer size", ["64 (lowest latency)", "128", "256", "512", "1024 (safest)"], (s) => String(s.audio_buffer), (v) => ({ audio_buffer: +v }), ["64", "128", "256", "512", "1024"]);
    this.range("Master volume (%)", 0, 100, 5, (s) => Math.round(s.master_volume * 100), (v) => ({ master_volume: v / 100 }));
    {
      const r = this.row("");
      const b = document.createElement("button");
      b.className = "btn small";
      b.textContent = "Play test tone";
      b.onclick = () => void audioTestTone();
      r.appendChild(b);
    }
    this.audioStatus.className = "hint";
    this.root.appendChild(this.audioStatus);

    this.section("Instrument (VST3)");
    {
      const r = this.row("Instrument");
      this.instSel = document.createElement("select");
      this.instSel.onchange = () => {
        const p = this.plugins.find((x) => x.path + "|" + x.cid === this.instSel!.value);
        this.change(p ? { vst_path: p.path, vst_cid: p.cid, audio_enabled: true } : { vst_path: null, vst_cid: null });
      };
      r.appendChild(this.instSel);
      this.refreshers.push(() => this.fillInstruments());
    }
    {
      const r = this.row("");
      r.classList.add("wrap");
      const mk = (label: string, fn: () => void) => {
        const b = document.createElement("button");
        b.className = "btn small";
        b.textContent = label;
        b.onclick = fn;
        r.appendChild(b);
      };
      mk("Open plugin window", () => void vstOpenGui().catch((e) => (this.vstStatus.textContent = String(e))));
      mk("Rescan", () => void vstRescan(true));
      mk("Add folder…", async () => {
        const dir = await open({ directory: true, title: "Folder containing .vst3 plugins" });
        if (typeof dir === "string" && !this.get().vst_scan_dirs.includes(dir)) {
          this.change({ vst_scan_dirs: [...this.get().vst_scan_dirs, dir] });
          void vstRescan(false);
        }
      });
    }
    this.vstStatus.className = "hint";
    this.root.appendChild(this.vstStatus);

    const note = document.createElement("p");
    note.className = "hint";
    note.textContent = "Shortcuts: Ctrl+M compact · Ctrl+T on top · Ctrl+L clear history · Esc panic · Ctrl+, settings · Ctrl+/- font size";
    this.root.appendChild(note);
    host.appendChild(this.root);
  }

  private section(title: string) {
    const h = document.createElement("h3");
    h.textContent = title;
    this.root.appendChild(h);
  }

  private fillDevices() {
    const sel = this.devSel;
    if (!sel) return;
    sel.textContent = "";
    sel.add(new Option("System default", ""));
    for (const d of this.audioDevices) sel.add(new Option(d.name + (d.is_default ? " (default)" : ""), d.id));
    const want = this.get().audio_device;
    if (want && !this.audioDevices.some((d) => d.id === want)) sel.add(new Option("(unavailable device)", want));
    sel.value = want ?? "";
  }

  setAudioDevices(devs: AudioDevice[]) {
    this.audioDevices = devs;
    this.fillDevices();
  }

  setAudioStatus(a: AudioStatus) {
    this.audioStatus.classList.toggle("err", !!a.error);
    if (a.error || a.instrument_error) this.audioStatus.textContent = a.error ?? `Instrument: ${a.instrument_error}`;
    else if (a.loading) this.audioStatus.textContent = "Loading instrument…";
    else if (a.running) {
      const buf = a.buffer_frames ? ` · ${a.buffer_frames} frames` : "";
      const lat = a.latency_ms ? ` · ≈${a.latency_ms.toFixed(1)} ms` : "";
      this.audioStatus.textContent = `${a.instrument ? a.instrument + " · " : ""}${a.device ?? ""} · ${a.sample_rate} Hz${buf}${lat}${a.xruns ? ` · ${a.xruns} glitches` : ""}`;
    } else this.audioStatus.textContent = "Audio output is off.";
  }

  private fillInstruments() {
    const sel = this.instSel;
    if (!sel) return;
    sel.textContent = "";
    sel.add(new Option("None", ""));
    for (const p of this.plugins) sel.add(new Option(p.vendor ? `${p.name} (${p.vendor})` : p.name, p.path + "|" + p.cid));
    const s = this.get();
    const cur = s.vst_path && s.vst_cid ? s.vst_path + "|" + s.vst_cid : "";
    if (cur && !this.plugins.some((p) => p.path + "|" + p.cid === cur)) sel.add(new Option("(missing plugin)", cur));
    sel.value = cur;
  }

  setVst(scanning: boolean, progress: string | null, plugins: PluginInfo[]) {
    this.plugins = plugins;
    this.fillInstruments();
    if (scanning) this.vstStatus.textContent = `Scanning${progress ? " " + progress : ""}…`;
    else if (!plugins.length) this.vstStatus.textContent = "No VST3 instruments found. Install one, or use Add folder…";
    else this.vstStatus.textContent = `${plugins.length} instrument${plugins.length > 1 ? "s" : ""}: ${plugins.map((p) => p.name).join(", ")}`;
  }

  toggle(force?: boolean) {
    this.root.classList.toggle("hidden", force === undefined ? undefined : !force);
  }
  get open() {
    return !this.root.classList.contains("hidden");
  }
  refresh() {
    this.refreshers.forEach((f) => f());
  }

  private row(label: string) {
    const r = document.createElement("label");
    r.className = "row";
    const t = document.createElement("span");
    t.textContent = label;
    r.appendChild(t);
    this.root.appendChild(r);
    return r;
  }

  private select(label: string, names: string[], cur: (s: Settings) => string, mk: (v: string) => Patch, values?: string[]) {
    const r = this.row(label);
    const sel = document.createElement("select");
    names.forEach((n, i) => sel.add(new Option(n, values ? values[i] : n)));
    sel.onchange = () => this.change(mk(sel.value));
    r.appendChild(sel);
    this.refreshers.push(() => (sel.value = cur(this.get())));
  }

  private check(label: string, cur: (s: Settings) => boolean, mk: (v: boolean) => Patch) {
    const r = this.row(label);
    const c = document.createElement("input");
    c.type = "checkbox";
    c.onchange = () => this.change(mk(c.checked));
    r.appendChild(c);
    this.refreshers.push(() => (c.checked = cur(this.get())));
  }

  private range(label: string, min: number, max: number, step: number, cur: (s: Settings) => number, mk: (v: number) => Patch) {
    const r = this.row(label);
    const i = document.createElement("input");
    i.type = "range";
    i.min = String(min);
    i.max = String(max);
    i.step = String(step);
    const out = document.createElement("output");
    i.oninput = () => {
      out.textContent = i.value;
      this.change(mk(+i.value));
    };
    r.append(i, out);
    this.refreshers.push(() => {
      i.value = String(cur(this.get()));
      out.textContent = i.value;
    });
  }
}
