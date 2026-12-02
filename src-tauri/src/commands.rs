use crate::audio::{AudioCmd, AudioHandle};
use crate::midi::{parser, MidiHub};
use crate::pipeline::{Emitter, EngineCfg, Event, Msg};
use crate::settings::Settings;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use std::time::Instant;
use tauri::ipc::Channel;
use tauri::State;

pub struct AppState {
    pub em: Emitter,
    pub tx: Sender<Msg>,
    pub hub: MidiHub,
    pub audio: AudioHandle,
    pub settings: Mutex<Settings>,
    pub settings_path: PathBuf,
    pub cache_path: PathBuf,
    pub vst_busy: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub t0: Instant,
    pub startup_us: Mutex<Option<u64>>,
}

#[derive(Serialize)]
pub struct Snapshot {
    pub settings: Settings,
    pub devices: Vec<String>,
    pub status: Event,
}

/// The frontend calls this once; all later updates arrive on `on_event` (no polling).
#[tauri::command]
pub fn subscribe(state: State<AppState>, on_event: Channel<Event>) -> Snapshot {
    state.em.set(on_event);
    let _ = state.tx.send(Msg::Resync);
    state.audio.send(AudioCmd::Refresh);
    state.em.emit(crate::vst::cached_event(&state.cache_path));
    let (devices, status) = state.hub.snapshot();
    Snapshot { settings: state.settings.lock().unwrap().clone(), devices, status }
}

#[tauri::command]
pub fn set_settings(state: State<AppState>, settings: Settings) -> Result<(), String> {
    let s = settings.sanitized();
    state.hub.set_channel(s.channel);
    let _ = state.tx.send(Msg::Config(EngineCfg::from(&s)));
    if state.settings.lock().unwrap().vst_cid != s.vst_cid {
        state.audio.send(AudioCmd::ClearGuard);
    }
    state.audio.send(AudioCmd::Configure(s.audio_cfg()));
    s.save(&state.settings_path).map_err(|e| e.to_string())?;
    *state.settings.lock().unwrap() = s;
    Ok(())
}

#[tauri::command]
pub fn select_device(state: State<AppState>, name: Option<String>) -> Result<(), String> {
    state.hub.select(name.clone());
    let mut s = state.settings.lock().unwrap();
    s.last_device = name;
    s.save(&state.settings_path).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn panic(state: State<AppState>) {
    crate::audio::all_notes_off(&state.audio.midi_slot);
    let _ = state.tx.send(Msg::Panic);
}

/// Feed raw MIDI bytes through the real parser/pipeline (self-test and benchmarks; no hardware needed).
/// Only available in debug builds or when CHORDLIVE_DEBUG=1.
#[tauri::command]
pub fn inject_midi(state: State<AppState>, bytes: Vec<u8>) -> Result<(), String> {
    if !(cfg!(debug_assertions) || std::env::var_os("CHORDLIVE_DEBUG").is_some()) {
        return Err("disabled".into());
    }
    let at = Instant::now();
    let ch = state.settings.lock().unwrap().channel;
    if let Some(m) = parser::parse_all(&bytes, ch) {
        state.audio.push_midi(m);
    }
    if let Some(ev) = parser::parse(&bytes, ch) {
        let _ = state.tx.send(Msg::Midi(at, ev));
    }
    Ok(())
}

/// Called by the frontend once the window has been shown.
#[tauri::command]
pub fn app_ready(state: State<AppState>) {
    let us = state.t0.elapsed().as_micros() as u64;
    *state.startup_us.lock().unwrap() = Some(us);
    crate::dlog!("startup: window shown {:.0} ms after backend start", us as f64 / 1000.0);
}

/// Latency probe: microseconds between a MIDI message's arrival (`t_us`) and now.
#[tauri::command]
pub fn perf_sample(state: State<AppState>, t_us: u64) -> u64 {
    (state.t0.elapsed().as_micros() as u64).saturating_sub(t_us)
}

#[derive(Serialize)]
pub struct Flags {
    pub bench: bool,
    pub startup_ms: Option<f64>,
}

#[tauri::command]
pub fn get_flags(state: State<AppState>) -> Flags {
    Flags {
        bench: std::env::var_os("CHORDLIVE_BENCH").is_some(),
        startup_ms: state.startup_us.lock().unwrap().map(|u| u as f64 / 1000.0),
    }
}

/// Self-test: play `cycles` chords (note-ons 2 ms apart, then releases) through the real pipeline.
/// Only in debug builds or with CHORDLIVE_DEBUG / CHORDLIVE_BENCH set.
#[tauri::command]
pub fn bench_run(state: State<AppState>, cycles: u32) -> Result<(), String> {
    if !(cfg!(debug_assertions) || std::env::var_os("CHORDLIVE_DEBUG").is_some() || std::env::var_os("CHORDLIVE_BENCH").is_some()) {
        return Err("disabled".into());
    }
    use crate::midi::parser::MidiEvent::*;
    use std::time::Duration;
    const CHORDS: [&[u8]; 6] = [&[48, 52, 55], &[45, 48, 52, 55], &[43, 47, 50, 53], &[41, 57, 60, 64], &[50, 53, 57, 60, 64], &[46, 53, 58, 62, 65]];
    let tx = state.tx.clone();
    std::thread::spawn(move || {
        for i in 0..cycles as usize {
            let c = CHORDS[i % CHORDS.len()];
            for &n in c {
                let _ = tx.send(Msg::Midi(Instant::now(), NoteOn(n, 90)));
                std::thread::sleep(Duration::from_millis(2));
            }
            std::thread::sleep(Duration::from_millis(100));
            for &n in c {
                let _ = tx.send(Msg::Midi(Instant::now(), NoteOff(n)));
            }
            std::thread::sleep(Duration::from_millis(70));
        }
    });
    Ok(())
}

/// Benchmark result sink: prints one line to stderr / file and exits the app.
#[tauri::command]
pub fn bench_report(app: tauri::AppHandle, text: String) {
    eprintln!("BENCH_RESULT {text}");
    if let Ok(p) = std::env::var("CHORDLIVE_BENCH_OUT") {
        let _ = std::fs::write(p, &text);
    }
    app.exit(0);
}

/// Play a short beep through the selected output (verifies device + volume).
#[tauri::command]
pub fn audio_test_tone(state: State<AppState>) {
    state.audio.send(AudioCmd::Tone);
}

/// Re-list output devices (e.g. after plugging in headphones).
#[tauri::command]
pub fn audio_refresh(state: State<AppState>) {
    state.audio.send(AudioCmd::Refresh);
}

/// Re-scan VST3 folders (changed plugins only unless `force`).
#[tauri::command]
pub fn vst_rescan(state: State<AppState>, force: bool) {
    let dirs = state.settings.lock().unwrap().vst_scan_dirs.clone();
    crate::vst::rescan(state.em.clone(), state.cache_path.clone(), dirs, force, state.vst_busy.clone());
}

/// Open the instrument's own editor window (preset browser, knobs). Async so the UI thread stays free.
#[tauri::command]
pub async fn vst_open_gui(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    crate::vst::gui::open(&app, &state.audio.plugin)
}
