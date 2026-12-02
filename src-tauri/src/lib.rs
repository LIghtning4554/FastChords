mod commands;
mod midi;
mod pipeline;
mod settings;

use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use tauri::Manager;

pub fn log_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| cfg!(debug_assertions) || std::env::var_os("CHORDLIVE_LOG").is_some())
}

/// Diagnostic logging to stderr (debug builds, or CHORDLIVE_LOG=1). Never touches the network.
#[macro_export]
macro_rules! dlog {
    ($($arg:tt)*) => { if $crate::log_enabled() { eprintln!("[chordlive] {}", format!($($arg)*)); } };
}

pub fn run() {
    let t0 = Instant::now();
    tauri::Builder::default()
        .setup(move |app| {
            let path = app.path().app_config_dir()?.join("settings.json");
            let settings = settings::Settings::load(&path);
            let em = pipeline::Emitter::default();
            let tx = pipeline::spawn(em.clone(), (&settings).into(), t0);
            let hub = midi::MidiHub::start(em.clone(), tx.clone(), settings.last_device.clone(), settings.channel);
            app.manage(commands::AppState { em, tx, hub, settings: Mutex::new(settings), settings_path: path });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::subscribe,
            commands::set_settings,
            commands::select_device,
            commands::panic,
            commands::inject_midi
        ])
        .run(tauri::generate_context!())
        .expect("error while running ChordLive");
}
