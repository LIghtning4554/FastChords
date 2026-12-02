# Playing a VST3 instrument inside ChordLive

ChordLive can host **one VST3 instrument** (a piano, synth, sampler…). The same MIDI stream drives the chord display
and the plugin, and audio goes out through your sound card. Because ChordLive keeps the MIDI keyboard open, you don't
need a DAW (and don't hit Windows' "device already in use" problem) just to hear your sounds while you see chords.

## Use it
1. Install any VST3 instrument (they live in `C:\Program Files\Common Files\VST3`). ChordLive never downloads plugins.
2. Settings → **Instrument (VST3)**: it scans automatically; use **Rescan** or **Add folder…** for other locations.
3. Pick the instrument. Audio output turns on and the plugin loads (big sample libraries can take a few seconds).
4. **Open plugin window** for presets and knobs. Your sound is saved when you change instrument or quit, and restored at startup.
5. Settings → **Sound**: choose the output device, buffer size (64–1024 frames) and master volume.

## Latency
Delay between pressing a key and hearing it ≈ the buffer size ÷ sample rate (e.g. 128 frames @ 48 kHz ≈ 2.7 ms) plus
the sound card driver's own latency (WASAPI shared mode typically adds ~10 ms). If you hear crackles, raise the buffer.
`Ctrl+Shift+P` shows the live buffer, callback CPU load and glitch count. ASIO (lowest latency) is not included.

## Safety nets
* Plugins are **scanned in a separate process** with a timeout, so a broken plugin can't hang or crash startup.
* If ChordLive dies while a plugin is loaded, it will **not auto-load that plugin next time** (pick it again to retry).
* Unplugging the audio device stops the stream cleanly; ChordLive retries every 2 s and resumes when it's back.
* **Panic** (`Esc`) and device unplug send all-notes-off to the plugin, so nothing sticks.

## Limits
VST3 only (no VST2/AU/CLAP), one instrument, stereo output, 32-bit float. Plugin windows are Windows-only for now.
Plugins run inside ChordLive's process: a plugin that crashes will take the app down (see the safety net above).
