mod audio;
mod commands;
mod midi;
mod pipeline;
mod settings;
mod vst;

/// Child-process entry for `chordlive --scan-vst3 <path>` (see `vst::scan`).
pub fn scan_vst3_main(path: &str) -> i32 {
    vst::scan::scan_main(path)
}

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
        .on_window_event(|window, event| {
            // The plugin editor is a second window: closing the main window must end the app (and close it).
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { .. } = event {
                    window.app_handle().exit(0);
                }
            }
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .setup(move |app| {
            let path = app.path().app_config_dir()?.join("settings.json");
            let settings = settings::Settings::load(&path);
            let em = pipeline::Emitter::default();
            let tx = pipeline::spawn(em.clone(), (&settings).into(), t0);
            let cache_path = app.path().app_config_dir()?.join("vst-cache.json");
            let vst_busy = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            vst::rescan(em.clone(), cache_path.clone(), settings.vst_scan_dirs.clone(), false, vst_busy.clone());
            let state_dir = app.path().app_config_dir()?.join("vst-state");
            let gui_app = app.handle().clone();
            let on_retire: std::sync::Arc<dyn Fn() + Send + Sync> = std::sync::Arc::new(move || vst::gui::close(&gui_app));
            let audio = audio::spawn(em.clone(), state_dir, on_retire);
            audio.send(audio::AudioCmd::Configure(settings.audio_cfg()));
            let hub = midi::MidiHub::start(em.clone(), tx.clone(), audio.midi_slot.clone(), settings.last_device.clone(), settings.channel);
            #[cfg(debug_assertions)]
            demo(tx.clone(), audio.clone());
            app.manage(commands::AppState { em, tx, hub, audio, settings: Mutex::new(settings), settings_path: path, cache_path, vst_busy, t0, startup_us: Mutex::new(None) });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::subscribe,
            commands::set_settings,
            commands::select_device,
            commands::panic,
            commands::inject_midi,
            commands::audio_test_tone,
            commands::audio_refresh,
            commands::vst_rescan,
            commands::vst_open_gui,
            commands::app_ready,
            commands::perf_sample,
            commands::get_flags,
            commands::bench_run,
            commands::bench_report
        ])
        .build(tauri::generate_context!())
        .expect("error while building ChordLive")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                // Persist the instrument's current sound so it comes back next time.
                let (tx, rx) = std::sync::mpsc::channel();
                app.state::<commands::AppState>().audio.send(audio::AudioCmd::SaveState(Some(tx)));
                let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
            }
        });
}

/// Debug-only visual self-test: CHORDLIVE_DEMO=1 plays a few chords through the real pipeline.
#[cfg(debug_assertions)]
fn demo(tx: std::sync::mpsc::Sender<pipeline::Msg>, audio: audio::AudioHandle) {
    use midi::parser::MidiEvent::*;
    use std::time::Duration;
    if std::env::var_os("CHORDLIVE_DEMO").is_none() {
        return;
    }
    std::thread::spawn(move || {
        let send = |e: midi::parser::MidiEvent| {
            match e {
                NoteOn(n, v) => audio.push_midi(midi::parser::MidiMsg::NoteOn { ch: 0, note: n, vel: v }),
                NoteOff(n) => audio.push_midi(midi::parser::MidiMsg::NoteOff { ch: 0, note: n, vel: 0 }),
                _ => {}
            }
            let _ = tx.send(pipeline::Msg::Midi(Instant::now(), e));
            audio.send(audio::AudioCmd::Peak);
        };
        std::thread::sleep(Duration::from_secs(4));
        let steps: &[(&[u8], u64)] = &[(&[55, 57, 60, 64], 3), (&[48, 52, 55, 58, 62], 3), (&[41, 60, 64, 67], 3), (&[46, 53, 60, 63, 65], 3)];
        for (notes, hold) in steps {
            for n in *notes {
                send(NoteOn(*n, 90));
                std::thread::sleep(Duration::from_millis(8)); // rolled chord
            }
            std::thread::sleep(Duration::from_secs(*hold));
            for n in *notes {
                send(NoteOff(*n));
            }
            std::thread::sleep(Duration::from_millis(600));
        }
    });
}
