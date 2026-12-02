# ChordLive — project rules (read first)

Real-time MIDI chord display. Tauri 2 (Rust) + plain TypeScript/Vite. Windows 10/11 is the primary target.

## Hard rules
- **Offline only.** No network calls at runtime, ever: no CDNs, web fonts, analytics, telemetry, update checks, online chord APIs. All assets (fonts included) are bundled. CSP stays strict (`connect-src ipc: http://ipc.localhost` only). Do not add updater/http/shell-open plugins.
- **No guitar fretboard mode.** Do not build, stub, or add a menu item for it.
- **Performance targets:** note-on → chord name on screen < 10 ms (pipeline; excludes the user-configurable settle window, default 30 ms); startup < 1 s; idle CPU ≈ 0 % (no polling timers in the frontend, engine thread blocks on `recv_timeout`); installer < ~15 MB.
- **MIDI is handled in Rust (midir).** Never Web MIDI. Rust pushes events via a Tauri `Channel`; the frontend never polls.
- **Heavy UI frameworks are banned.** Plain TS, SVG for the keyboard.

## Sound / VST3 hosting (Stage 3)
- **VST3 only** (the SDK is MIT; VST2 can't be licensed). One instrument at a time. **Never bundle or download plugins**; offline rule still applies.
- The audio callback (`audio/mod.rs`) is real-time: **no allocation, locks (try_lock only), logging or blocking** inside it. Plugins are loaded on the `audio-ctl` thread and handed over via `Handoff`; they are retired back to that thread and **dropped only after the control `PluginHandle` and editor window are gone** (`retire()`).
- Plugins are probed in a **child process** (`chordlive --scan-vst3 <path>`, 10 s timeout). `vst-active.lock` is the crash guard (see `docs/VST.md`).
- VST3 enum constants are `c_uint` on Linux but `c_int` on Windows: always cast with `as _`. Type-check Windows code from Linux with `cargo check --target x86_64-pc-windows-gnu` (needs `gcc-mingw-w64-x86-64`, `binutils-mingw-w64-x86-64`).
- Host tests load real plugins (DISTRHO `Kars`/`Nekobi`, apt `dpf-plugins-vst3`); they serialize on `PLUGIN_LOCK` and skip if absent.

## Architecture
- `src-tauri/chord_engine/` — pure library crate, **no Tauri/UI deps**. Stable entry points: `analyze_notes` (MIDI notes) and `analyze_pcs` (chroma; reserved for Stage 2). All changes need table tests in `tests/table.rs`.
- `src-tauri/src/midi/` parser, note state, device watcher; `settings/` JSON config; `pipeline.rs` engine thread + debounce.
- `src/` frontend. `components/ChordView.ts` is reusable (hero / compact / chip) so a Stage 2 timeline can reuse it.

## Stage plan
- Stage 1 (current): live MIDI chord display. Milestones in the plan file / README.
- Stage 2 (NOT built yet): drag-and-drop audio analysis + chord timeline. Only `docs/STAGE2.md` exists. Do not add Stage 2 code or UI until asked.

## Commands
- Engine tests: `cd src-tauri && cargo test -p chord_engine`
- Dev: `npm install && npm run tauri dev`; Windows installers: `npm run tauri build`
- Commit after each milestone.
