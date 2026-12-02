# Stage 2 plan (not built): audio file chord analysis

Goal: drag an audio file onto the window and get the song's chords on a timeline, fully offline.
**No Stage 2 code or UI exists yet.** Stage 1 keeps the seams ready:

* `chord_engine::analyze_pcs(weights: &[f32; 12], bass_pc, opts)` accepts a chroma frame and returns the same
  `Analysis` (best + alternatives) as live MIDI.
* `src/components/ChordView.ts` renders from a minimal `ChordLike` (`name/root/quality/ext/bass`), so a timeline
  can reuse it as a cell (the history strip already does, in `chip` mode).

## Pipeline
1. **Decode** (Rust, offline): `symphonia` (MP3/AAC/FLAC/OGG/WAV/ALAC) → mono f32 → resample to ~11.025 kHz (`rubato`).
2. **Features:** short-time FFT (`realfft`/`rustfft`) with ~4096-sample windows, hop ~512–1024; fold spectrum into 12
   pitch classes (chroma) between ~55–2000 Hz with log-frequency mapping and tuning estimation (±50 cents).
   Optional harmonic–percussive separation / chroma smoothing (median filter) and beat tracking to align frames to beats.
3. **Chord decision:** per beat/segment, score chroma against the same template table the live engine uses
   (reusing `analyze_pcs` thresholds, or cosine similarity against weighted templates), then **Viterbi/HMM smoothing**
   with a sticky transition matrix so the timeline doesn't flicker. Bass estimation from a low-pass chroma gives slash chords.
4. **Output:** `Vec<{start_s, end_s, Chord}>` sent to the frontend; the timeline draws `ChordView` cells aligned to a waveform/beat grid and can follow playback.
5. **Option B (accuracy upgrade):** a small bundled neural chord model (tens of MB max) run with `tract` (pure Rust ONNX) or `ort`.
   Must ship inside the installer and need no downloads.

## Crates to evaluate
| purpose | candidates |
|---|---|
| decoding | `symphonia` |
| resampling | `rubato` |
| FFT / STFT | `realfft`, `rustfft`, `spectrum-analyzer` |
| chroma / beat / onset | `aus`, `bliss-audio` (features), hand-rolled chroma (simple), `aubio-rs` (C dep, check packaging) |
| HMM / Viterbi | hand-rolled (small), `hmmm`, `ndarray` |
| ML inference (option B) | `tract-onnx`, `ort` (bundles ONNX Runtime; check size) |
| file drop | Tauri 2 drag-drop events (`tauri::DragDropEvent`) |

## Constraints carried over from Stage 1
Offline only; keep installer small (decide model size budget up front); analysis runs on a worker thread and streams
progress through the same `Channel` mechanism; no fretboard view.

## Milestones
1. File drop + decode + waveform. 2. Chroma + template matching, show raw timeline. 3. Beat sync + HMM smoothing.
4. Playback cursor + export (JSON / text chord sheet). 5. Optional model.
