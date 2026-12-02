# ChordLive

Real-time chord names from a USB MIDI controller. Windows 10/11 first. Tauri 2 (Rust) + plain TypeScript.
**Fully offline**: no network calls, fonts and assets are bundled, and the webview CSP forbids remote requests.

## Features
* MIDI input device dropdown, auto-connect to the last device, hot-plug/reconnect, status dot with activity pulse
* Note on/off (velocity-0 note-on = off), sustain pedal (CC64) with a "sustained notes count" setting, channel filter, Panic button
* Chord engine: single notes, intervals, power chords, triads, 6/7/9/11/13 families, sus, add, altered dominants, inversions/slash chords, missing 5ths, ranked alternatives (up to 3)
* Auto / Sharps / Flats spelling and optional key selector; configurable settle window (default 30 ms) so rolled chords don't flicker
* Big chord name, note names + intervals from the root, alternatives row, 88/61/49-key SVG piano (root/bass/other colours, sustained dimmed), history strip
* **Host a VST3 piano/synth**: hear your own sounds while the chords are shown (no DAW needed, so no MIDI-port conflicts). See `docs/VST.md`
* Dark/light theme, font size, compact mode, always-on-top, green-screen / transparent background for OBS
* Settings and window size/position are remembered (`%APPDATA%\app.chordlive\settings.json`)

Shortcuts: `Ctrl+M` compact · `Ctrl+T` always on top · `Ctrl+L` clear history · `Esc` panic (closes settings first) · `Ctrl+,` settings · `Ctrl+=` / `Ctrl+-` font size · `Ctrl+Shift+P` latency overlay

OBS tip: use *Background → Green screen* with a Chroma Key filter (most reliable). *Transparent* needs OBS Window Capture with "Allow transparency"; some capture methods drop alpha.

## Sound (VST3)
Settings → *Instrument (VST3)* → pick a plugin → play. Details, latency tips and limits: [`docs/VST.md`](docs/VST.md).
Plugins are yours: ChordLive only loads VST3 files already installed on the PC and never downloads anything.

## Prerequisites
* [Rust](https://rustup.rs) (stable) and Node.js 20+
* **Windows:** Visual Studio Build Tools ("Desktop development with C++") and the WebView2 runtime (preinstalled on Windows 11 and current Windows 10)
* **Linux (dev only):** `libwebkit2gtk-4.1-dev libgtk-3-dev libasound2-dev libayatana-appindicator3-dev librsvg2-dev build-essential`

## Run in dev mode
```sh
npm install
npm run tauri dev
```
Debug builds log MIDI/chord events to the terminal (`[chordlive] ...`). Set `CHORDLIVE_LOG=1` for logs in release builds.
`CHORDLIVE_DEMO=1` (debug builds) plays a few chords with no hardware.

## Tests
```sh
cd src-tauri
cargo test --workspace          # 166-row chord table suite, MIDI parser/note state/settings, and VST3 host tests
npm run typecheck               # from the repo root
```
The VST host tests load a **real** VST3 and render audio offline; they are skipped when none is installed.
On Linux: `sudo apt install dpf-plugins-vst3` (free DISTRHO plugins) enables them.
Try the engine from a shell: `cargo run -p chord_engine --example analyze -- 55 57 60 64`

## Build the Windows installer (.msi and .exe)
```sh
npm install
npm run tauri build
```
Output in `src-tauri/target/release/bundle/msi/` and `.../nsis/` (about 2 MB and 1.5 MB). The GitHub Actions workflow
`.github/workflows/windows-build.yml` builds both on every push and uploads them as the `ChordLive-windows` artifact.
The installer only fetches the WebView2 runtime at *install* time if the PC lacks it; the app itself never uses the network.

## Layout
```
src-tauri/chord_engine/   pure Rust chord engine (no UI deps) + tests/table.rs
src-tauri/src/midi/       parser, note state, device watcher
src-tauri/src/settings/   JSON config
src-tauri/src/pipeline.rs engine thread, debounce, events to the frontend
src-tauri/src/audio/      audio output (cpal) + real-time render callback
src-tauri/src/vst/        VST3 scanner (child process), host, plugin window, state
src/                      frontend (components/ChordView.ts is reusable for a Stage 2 timeline)
docs/                     PERFORMANCE.md, STAGE2.md
```
See `CLAUDE.md` for the project rules (offline only, no fretboard, performance targets).
