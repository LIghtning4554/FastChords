const SVG = "http://www.w3.org/2000/svg";
const RANGES: Record<number, [number, number]> = { 88: [21, 108], 61: [36, 96], 49: [36, 84] };
const BLACK = new Set([1, 3, 6, 8, 10]);
const WW = 24, WH = 140, BW = 14, BH = 88;

interface Key { rect: SVGRectElement; cls: string; black: boolean }

/** SVG piano. Built once per range; updates only touch keys whose state changed. */
export class Keyboard {
  private svg: SVGSVGElement;
  private keys = new Map<number, Key>();
  private lo = 21;
  private hi = 108;
  private edgeL: SVGPolygonElement;
  private edgeR: SVGPolygonElement;
  private count = 0;

  constructor(host: HTMLElement) {
    this.svg = document.createElementNS(SVG, "svg");
    this.svg.setAttribute("class", "kb");
    this.svg.setAttribute("preserveAspectRatio", "xMidYMid meet");
    host.appendChild(this.svg);
    this.edgeL = document.createElementNS(SVG, "polygon");
    this.edgeR = document.createElementNS(SVG, "polygon");
    this.setRange(88);
  }

  setRange(n: number) {
    if (n === this.count) return;
    this.count = n;
    [this.lo, this.hi] = RANGES[n] ?? RANGES[88];
    this.svg.textContent = "";
    this.keys.clear();
    const white: number[] = [];
    for (let m = this.lo; m <= this.hi; m++) if (!BLACK.has(m % 12)) white.push(m);
    const x = new Map<number, number>();
    white.forEach((m, i) => x.set(m, i * WW));
    const mk = (m: number, black: boolean, px: number) => {
      const r = document.createElementNS(SVG, "rect");
      r.setAttribute("x", String(px));
      r.setAttribute("y", "0");
      r.setAttribute("width", String(black ? BW : WW));
      r.setAttribute("height", String(black ? BH : WH));
      r.setAttribute("rx", "2");
      r.setAttribute("class", black ? "k b" : "k w");
      this.svg.appendChild(r);
      this.keys.set(m, { rect: r, cls: r.getAttribute("class")!, black });
    };
    for (const m of white) mk(m, false, x.get(m)!);
    for (let m = this.lo; m <= this.hi; m++) {
      if (BLACK.has(m % 12)) mk(m, true, (x.get(m - 1) ?? x.get(m + 1)! - WW) + WW - BW / 2);
    }
    const w = white.length * WW;
    this.svg.setAttribute("viewBox", `0 0 ${w} ${WH + 6}`);
    this.edgeL.setAttribute("points", `0,${WH + 6} 10,${WH + 6} 5,${WH - 6}`);
    this.edgeR.setAttribute("points", `${w},${WH + 6} ${w - 10},${WH + 6} ${w - 5},${WH - 6}`);
    this.edgeL.setAttribute("class", "edge");
    this.edgeR.setAttribute("class", "edge");
    this.svg.append(this.edgeL, this.edgeR);
  }

  /** `rootPc` = pitch class of the chord root (or -1). Lowest sounding note is marked as bass. */
  update(held: number[], sustained: number[], rootPc: number) {
    const state = new Map<number, string>();
    const all = [...held, ...sustained];
    const lowest = all.length ? Math.min(...all) : -1;
    const role = (m: number, sus: boolean) => {
      let c = m % 12 === rootPc ? "root" : m === lowest ? "bass" : "other";
      if (m === lowest && c === "root") c += " low";
      return sus ? c + " sus" : c;
    };
    for (const m of sustained) state.set(m, role(m, true));
    for (const m of held) state.set(m, role(m, false));
    let below = false, above = false;
    for (const m of state.keys()) {
      if (m < this.lo) below = true;
      if (m > this.hi) above = true;
    }
    for (const [m, k] of this.keys) {
      const want = (k.black ? "k b" : "k w") + (state.has(m) ? " on " + state.get(m) : "");
      if (want !== k.cls) {
        k.cls = want;
        k.rect.setAttribute("class", want);
      }
    }
    this.edgeL.classList.toggle("lit", below);
    this.edgeR.classList.toggle("lit", above);
  }
}
