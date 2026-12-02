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
    pub settings: Mutex<Settings>,
    pub settings_path: PathBuf,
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
    let (devices, status) = state.hub.snapshot();
    Snapshot { settings: state.settings.lock().unwrap().clone(), devices, status }
}

#[tauri::command]
pub fn set_settings(state: State<AppState>, settings: Settings) -> Result<(), String> {
    let s = settings.sanitized();
    state.hub.set_channel(s.channel);
    let _ = state.tx.send(Msg::Config(EngineCfg::from(&s)));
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
    if let Some(ev) = parser::parse(&bytes, state.settings.lock().unwrap().channel) {
        let _ = state.tx.send(Msg::Midi(at, ev));
    }
    Ok(())
}
