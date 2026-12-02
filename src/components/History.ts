import type { Chord } from "../ipc";
import { ChordView } from "./ChordView";

/** Strip of the most recent distinct chords (newest first). */
export class History {
  private list: Chord[] = [];
  private strip: HTMLElement;
  private max = 12;

  constructor(host: HTMLElement, onClear?: () => void) {
    const wrap = document.createElement("div");
    wrap.className = "hist";
    this.strip = document.createElement("div");
    this.strip.className = "hist-strip";
    const btn = document.createElement("button");
    btn.className = "btn small";
    btn.textContent = "Clear";
    btn.title = "Clear history (Ctrl+L)";
    btn.onclick = () => {
      this.clear();
      onClear?.();
    };
    wrap.append(this.strip, btn);
    host.appendChild(wrap);
  }

  setMax(n: number) {
    this.max = n;
    if (this.list.length > n) {
      this.list.length = n;
      this.draw();
    }
  }

  push(c: Chord) {
    if (this.list[0]?.name === c.name) return;
    this.list.unshift(c);
    this.list.length = Math.min(this.list.length, this.max);
    this.draw();
  }

  clear() {
    this.list = [];
    this.draw();
  }

  private draw() {
    this.strip.textContent = "";
    this.list.forEach((c, i) => {
      const chip = document.createElement("div");
      chip.className = "chip" + (i === 0 ? " newest" : "");
      new ChordView(chip, "chip").renderChord(c);
      this.strip.appendChild(chip);
    });
  }
}
