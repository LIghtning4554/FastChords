import { type AudioStatus, audioRefresh, benchReport, benchRun, getFlags, perfSample } from "../ipc";

type Kind = "notes_dom" | "notes_paint" | "chord_dom" | "chord_paint";
const KINDS: Kind[] = ["notes_dom", "notes_paint", "chord_dom", "chord_paint"];

const pct = (a: number[], p: number) => {
  if (!a.length) return 0;
  const s = [...a].sort((x, y) => x - y);
  return s[Math.min(s.length - 1, Math.floor((p / 100) * s.length))];
};

/**
 * Latency probe (Ctrl+Shift+P). Costs nothing while disabled.
 * Latency = MIDI message arrival in Rust → this point in the frontend, measured by Rust.
 * `dom` = right after the DOM update; `paint` = next animation frame callback.
 * Includes the JS→Rust probe call, so figures are a conservative upper bound.
 */
export class PerfOverlay {
  enabled = false;
  private samples: Record<Kind, number[]> = { notes_dom: [], notes_paint: [], chord_dom: [], chord_paint: [] };
  private box = document.createElement("pre");
  private timer = 0;
  private audio: AudioStatus | null = null;
  private tick = 0;

  constructor(host: HTMLElement) {
    this.box.className = "perf hidden";
    host.appendChild(this.box);
  }

  toggle() {
    this.enabled = !this.enabled;
    this.box.classList.toggle("hidden", !this.enabled);
    window.clearInterval(this.timer);
    if (this.enabled) {
      void audioRefresh();
      this.timer = window.setInterval(() => {
        if (++this.tick % 2 === 0) void audioRefresh(); // ask for fresh audio stats once a second (only while the overlay is open)
        this.draw();
      }, 500);
    }
  }

  setAudio(a: AudioStatus) {
    this.audio = a;
  }

  /** Call right after an event has been rendered. */
  mark(type: "notes" | "chord", t_us: number) {
    if (!this.enabled) return;
    const rec = (k: Kind) => void perfSample(t_us).then((us) => this.samples[k].push(us / 1000));
    rec(`${type}_dom` as Kind);
    requestAnimationFrame(() => rec(`${type}_paint` as Kind));
  }

  stats() {
    const out: Record<string, { n: number; p50: number; p95: number; p99: number; max: number }> = {};
    for (const k of KINDS) {
      const a = this.samples[k];
      out[k] = { n: a.length, p50: pct(a, 50), p95: pct(a, 95), p99: pct(a, 99), max: a.length ? Math.max(...a) : 0 };
    }
    return out;
  }

  private draw() {
    const st = this.stats();
    const f = (n: number) => n.toFixed(1).padStart(5);
    this.box.textContent =
      "latency ms      n   p50   p95   p99   max\n" +
      KINDS.map((k) => `${k.padEnd(12)} ${String(st[k].n).padStart(4)} ${f(st[k].p50)} ${f(st[k].p95)} ${f(st[k].p99)} ${f(st[k].max)}`).join("\n") +
      "\n(arrival→dom / next frame; includes probe call)" +
      (this.audio?.running
        ? `\naudio: ${this.audio.sample_rate} Hz · buffer ${this.audio.buffer_frames ?? "?"} (${(this.audio.latency_ms ?? 0).toFixed(1)} ms) · CPU ${this.audio.cpu_load_pct}% (avg ${this.audio.avg_callback_us.toFixed(0)} µs/callback) · glitches ${this.audio.xruns}`
        : "\naudio: off");
  }

  /** Headless self-test used for the performance report (CHORDLIVE_BENCH=1). */
  async autorun(settleMs: number) {
    const flags = await getFlags();
    if (!flags.bench) return;
    this.toggle();
    const cycles = 150;
    await benchRun(cycles);
    const t0 = performance.now();
    while (this.samples.chord_paint.length < cycles && performance.now() - t0 < 60000) await new Promise((r) => setTimeout(r, 250));
    await audioRefresh();
    await new Promise((r) => setTimeout(r, 400));
    await benchReport(JSON.stringify({ audio: this.audio, settle_ms: settleMs, startup_ms: flags.startup_ms, cycles, stats: this.stats() }));
  }
}
