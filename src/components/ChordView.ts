import type { Analysis, Chord } from "../ipc";

/** Minimal shape needed to draw a chord, so a Stage 2 timeline can reuse this component. */
export type ChordLike = Pick<Chord, "name" | "root" | "quality" | "ext" | "bass">;
export type ChordViewMode = "hero" | "chip";

function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls: string, parent?: HTMLElement) {
  const e = document.createElement(tag);
  e.className = cls;
  parent?.appendChild(e);
  return e;
}

/** Draws a chord symbol: big root+quality, small extension and slash bass. */
export class ChordView {
  readonly root: HTMLElement;
  private name: HTMLElement;
  private big: HTMLElement;
  private ext: HTMLElement;
  private bass: HTMLElement;
  private notes?: HTMLElement;
  private alts?: HTMLElement;
  private lastName = "";

  constructor(host: HTMLElement, readonly mode: ChordViewMode) {
    this.root = el("div", `cv cv-${mode}`, host);
    this.name = el("div", "cv-name", this.root);
    this.big = el("span", "cv-big", this.name);
    this.ext = el("span", "cv-ext", this.name);
    this.bass = el("span", "cv-bass", this.name);
    if (mode === "hero") {
      this.notes = el("div", "cv-notes", this.root);
      this.alts = el("div", "cv-alts", this.root);
      new ResizeObserver(() => this.fit()).observe(this.root);
    }
  }

  setFaded(faded: boolean) {
    this.root.classList.toggle("faded", faded);
  }

  /** Draw a plain chord symbol (chip / timeline use). */
  renderChord(c: ChordLike) {
    this.setSymbol(c.root + c.quality, c.ext, c.bass ? "/" + c.bass : "");
  }

  /** Full live display from an analysis result. */
  render(a: Analysis, showAlts: boolean) {
    const b = a.best;
    if (b) {
      this.renderChord(b);
    } else {
      // Unknown cluster: show the note names rather than a placeholder.
      const names = [...new Set(a.notes.map((n) => n.name))].join(" ");
      this.setSymbol(names, "", "");
    }
    if (this.notes) {
      this.notes.textContent = "";
      const tones = b?.tones ?? [...new Map(a.notes.map((n) => [n.pc, n])).values()].map((n) => ({ name: n.name, label: "" }));
      for (const t of tones) {
        const cell = el("div", "cv-cell", this.notes);
        el("div", "cv-note", cell).textContent = t.name;
        el("div", "cv-int", cell).textContent = t.label;
      }
    }
    if (this.alts) {
      this.alts.textContent = "";
      if (showAlts) for (const c of a.alternatives) el("span", "cv-alt", this.alts).textContent = c.name;
    }
  }

  private setSymbol(big: string, ext: string, bass: string) {
    const name = big + ext + bass;
    this.big.textContent = big;
    this.ext.textContent = ext;
    this.bass.textContent = bass;
    if (name !== this.lastName) {
      this.lastName = name;
      this.fit();
    }
  }

  /** Shrink the symbol if it would overflow its box (long names like Cmaj7#11/Bb). */
  fit() {
    if (this.mode !== "hero") return;
    this.name.style.fontSize = "";
    const avail = this.root.clientWidth * 0.96;
    const w = this.name.scrollWidth;
    if (w > avail && avail > 0) this.name.style.fontSize = `${(parseFloat(getComputedStyle(this.name).fontSize) * avail) / w}px`;
  }
}
