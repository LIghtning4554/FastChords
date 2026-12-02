/** Grey = disconnected, green = connected; pulses on MIDI activity (no timers: Web Animations). */
export class StatusDot {
  readonly el = document.createElement("span");
  constructor(host: HTMLElement) {
    this.el.className = "dot";
    host.appendChild(this.el);
  }
  set(connected: boolean, title: string) {
    this.el.classList.toggle("on", connected);
    this.el.title = title;
  }
  pulse() {
    this.el.animate([{ transform: "scale(1.9)", opacity: 1 }, { transform: "scale(1)", opacity: 0.9 }], { duration: 160 });
  }
}
