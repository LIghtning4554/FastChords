# Performance report

Measured in a Linux cloud container (4 vCPU, no GPU) with the **release** build, WebKitGTK under Xvfb
(software rendering). **These are indicative only.** The real target is Windows 10/11 + WebView2: re-measure
there with `Ctrl+Shift+P` (live latency overlay) and see "Measure it yourself" below.

## Method
* `t_us` is stamped in Rust when a MIDI message arrives (midir callback thread).
* After the frontend handles the event it calls a tiny Rust command; Rust returns `now - t_us`.
  * **dom** = right after the DOM/SVG update. **paint** = next `requestAnimationFrame` callback.
  * The probe's own JS→Rust call is included, so numbers are a conservative upper bound.
* Self-test (`CHORDLIVE_BENCH=1`) plays 150 chord cycles (3–5 notes, 2 ms apart) through the real parser,
  engine thread and IPC channel, no mock.

## Results (ms)
| settle window | event | p50 | p95 | p99 | max |
|---|---|---|---|---|---|
| 0 ms | chord name in DOM | 4.5 | 9.9 | 12.0 | 12.4 |
| 0 ms | chord name, next frame | 13.4 | 20.9 | 24.1 | 25.2 |
| 0 ms | keyboard key lit, DOM | 3.3 | 9.9 | 12.0 | 12.7 |
| 30 ms (default) | keyboard key lit, DOM | 1.4 | 5.5 | 7.8 | 36.5 |
| 30 ms (default) | chord name in DOM | 32.1 | 36.9 | 38.3 | 39.2 |
| 30 ms (default) | chord name, next frame | 42.3 | 50.6 | 52.4 | 53.9 |

* With the default 30 ms settle window the chord name appears ~2 ms **after the window closes** (32 ms − 30 ms),
  which is by design (rolled chords must not flicker). With settle = 0 the name reaches the DOM in ~4.5 ms median.
* "Next frame" adds up to one display refresh (~16 ms at 60 Hz) that no app can avoid; under Xvfb the cadence is
  coarse, so treat the paint rows as pessimistic.
* Engine alone: **1.1 µs** mean per analysis (`cargo run --release -p chord_engine --example bench`).

## Other targets
| target | result |
|---|---|
| Startup (backend start → window shown, after first paint) | ~315–330 ms (Linux) — target < 1 s |
| Idle CPU (30 s, window open, nothing playing) | 2 ticks / 30 s ≈ 0.07 % of one core — target ≈ 0 % |
| Release binary | 5.4 MB (Linux) |
| Windows installers (CI build) | MSI 2.09 MiB, NSIS .exe 1.44 MiB — well under the ~15 MB target |

Why idle is ~0: the engine thread blocks on `recv`; the frontend has no timers or polling; the only periodic
work is the 1.5 s MIDI port re-listing (no hot-plug callback exists in midir/WinMM).

## Measure it yourself (Windows)
1. `npm run tauri dev` (or the installed app), press **Ctrl+Shift+P**, play: the overlay shows p50/p95/p99.
2. Headless self-test (PowerShell): `$env:CHORDLIVE_BENCH=1; $env:CHORDLIVE_BENCH_OUT="bench.json"; .\ChordLive.exe`
   → writes the JSON above and exits. Use `settle_ms` in `%APPDATA%\app.chordlive\settings.json` to compare.
3. Idle CPU: Task Manager → Details, check `ChordLive.exe` and the `msedgewebview2.exe` children after 30 s idle.

## Sound path (Stage 3: VST3 instrument + audio output)
Measured the same way (Linux container, release build). The container has **no sound card**, so an ALSA `null` device
was used. It is not paced like real hardware (it asks for audio as fast as the CPU allows), so only the *per-callback* cost
is meaningful, not the CPU it burns while spinning.

| item | result |
|---|---|
| Audio callback cost, DISTRHO Kars loaded, 128-frame buffer @ 48 kHz | ≈ 1 µs average, ≈ 0.04 % of one core at the real callback rate (375/s); 1 glitch at start-up (cold first callback) |
| Chord name in DOM with audio + instrument active, settle 0 ms | p50 5.4 ms, p95 11.0 ms, p99 13.1 ms (Xvfb, null device spinning a core: pessimistic) |
| Idle with audio output **off** | 0 ticks / 30 s (unchanged) |
| Output buffer → latency | 64/128/256/512/1024 frames = 1.3/2.7/5.3/10.7/21.3 ms @ 48 kHz, plus driver latency (WASAPI shared ≈ +10 ms) |
| Release binary | 5.9 MB on Linux (was 5.4 MB) |

* MIDI reaches the instrument via a lock-free ring straight from the MIDI callback; it never waits for chord analysis.
* With the audio output **off** the audio thread is blocked on a channel: zero cost. With it on and the instrument idle,
  cost is one plugin `process()` call per buffer (instrument dependent).
* Windows real-world numbers: open `Ctrl+Shift+P` while playing; it shows buffer ms, callback CPU % and glitch count.
