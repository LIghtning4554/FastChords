import type { Settings } from "../ipc";

const KEYS = ["C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B", "Cm", "C#m", "Dm", "Ebm", "Em", "Fm", "F#m", "Gm", "G#m", "Am", "Bbm", "Bm"];

type Patch = Partial<Settings>;

export class SettingsPanel {
  readonly root = document.createElement("aside");
  private refreshers: (() => void)[] = [];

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

    const note = document.createElement("p");
    note.className = "hint";
    note.textContent = "Shortcuts: Ctrl+M compact · Ctrl+T on top · Ctrl+L clear history · Esc panic · Ctrl+, settings · Ctrl+/- font size";
    this.root.appendChild(note);
    host.appendChild(this.root);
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
