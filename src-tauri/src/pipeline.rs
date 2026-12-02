//! Engine thread: MIDI events → note state → immediate `Notes` event, debounced `Chord` event.
//! Blocks on `recv`/`recv_timeout`, so it costs nothing while idle.
use crate::midi::note_state::NoteState;
use crate::midi::parser::MidiEvent;
use crate::settings::Settings;
use chord_engine::{analyze_notes, Analysis, SpellOptions};
use serde::Serialize;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::ipc::Channel;

/// Everything pushed to the frontend. `t_us` = microseconds since app start when the
/// triggering MIDI message arrived (used for latency measurement).
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Notes { held: Vec<u8>, sustained: Vec<u8>, pedal: bool, seq: u64, t_us: u64 },
    Chord { analysis: Analysis, seq: u64, t_us: u64 },
    Status { connected: bool, device: Option<String>, error: Option<String> },
    Devices { devices: Vec<String> },
    Audio {
        running: bool,
        device: Option<String>,
        sample_rate: Option<u32>,
        buffer_frames: Option<u32>,
        latency_ms: Option<f32>,
        error: Option<String>,
        instrument: Option<String>,
        instrument_error: Option<String>,
        loading: bool,
        xruns: u32,
        cpu_load_pct: u32,
        avg_callback_us: f32,
    },
    AudioDevices { devices: Vec<crate::audio::AudioDeviceInfo> },
    Vst { scanning: bool, progress: Option<String>, plugins: Vec<crate::vst::module::PluginInfo> },
}

#[derive(Clone, Default)]
pub struct Emitter(Arc<Mutex<Option<Channel<Event>>>>);

impl Emitter {
    pub fn set(&self, c: Channel<Event>) {
        *self.0.lock().unwrap() = Some(c);
    }
    pub fn emit(&self, e: Event) {
        if let Some(c) = &*self.0.lock().unwrap() {
            let _ = c.send(e);
        }
    }
}

pub enum Msg {
    Midi(Instant, MidiEvent),
    /// Clear all notes (panic button, device unplugged).
    Panic,
    Config(EngineCfg),
    /// Re-send current notes + last chord (frontend reloaded).
    Resync,
}

#[derive(Clone, Copy, Debug)]
pub struct EngineCfg {
    pub settle_ms: u32,
    pub sustain_counts: bool,
    pub opts: SpellOptions,
}

impl From<&Settings> for EngineCfg {
    fn from(s: &Settings) -> Self {
        EngineCfg { settle_ms: s.settle_ms, sustain_counts: s.sustain_counts, opts: s.spell_options() }
    }
}

pub fn spawn(em: Emitter, cfg: EngineCfg, t0: Instant) -> Sender<Msg> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("engine".into())
        .spawn(move || run(rx, em, cfg, t0))
        .expect("spawn engine thread");
    tx
}

struct Engine {
    em: Emitter,
    cfg: EngineCfg,
    st: NoteState,
    seq: u64,
    last_us: u64,
    last_sig: Option<Vec<u8>>,
    last_chord: Option<Event>,
}

impl Engine {
    fn notes_event(&self) -> Event {
        Event::Notes {
            held: self.st.held(),
            sustained: self.st.sustained(),
            pedal: self.st.pedal(),
            seq: self.seq,
            t_us: self.last_us,
        }
    }

    fn emit_notes(&mut self) {
        self.seq += 1;
        let e = self.notes_event();
        crate::dlog!("notes held={:?} sustained={:?} pedal={}", self.st.held(), self.st.sustained(), self.st.pedal());
        self.em.emit(e);
    }

    /// Recompute the chord name. An empty set keeps the last chord on screen (UI fades it).
    fn flush(&mut self, force: bool) {
        let notes = self.st.sounding(self.cfg.sustain_counts);
        if notes.is_empty() {
            return;
        }
        if !force && self.last_sig.as_ref() == Some(&notes) {
            return;
        }
        let analysis = analyze_notes(&notes, &self.cfg.opts);
        crate::dlog!("chord {:?} alts {:?}", analysis.name(), analysis.alternatives.iter().map(|c| &c.name).collect::<Vec<_>>());
        let e = Event::Chord { analysis, seq: self.seq, t_us: self.last_us };
        self.last_chord = Some(e.clone());
        self.last_sig = Some(notes);
        self.em.emit(e);
    }
}

fn run(rx: mpsc::Receiver<Msg>, em: Emitter, cfg: EngineCfg, t0: Instant) {
    let mut e = Engine { em, cfg, st: NoteState::default(), seq: 0, last_us: 0, last_sig: None, last_chord: None };
    let mut deadline: Option<Instant> = None;
    loop {
        let msg = match deadline {
            None => match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => return,
            },
            Some(d) => match rx.recv_timeout(d.saturating_duration_since(Instant::now())) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
        };
        match msg {
            None => {
                deadline = None;
                e.flush(false);
            }
            Some(Msg::Midi(at, ev)) => {
                if e.st.apply(ev) {
                    e.last_us = at.saturating_duration_since(t0).as_micros() as u64;
                    e.emit_notes();
                    if e.cfg.settle_ms == 0 {
                        deadline = None;
                        e.flush(false);
                    } else {
                        deadline = Some(Instant::now() + Duration::from_millis(e.cfg.settle_ms as u64));
                    }
                }
            }
            Some(Msg::Panic) => {
                deadline = None;
                e.last_us = t0.elapsed().as_micros() as u64;
                if e.st.clear() {
                    e.emit_notes();
                }
            }
            Some(Msg::Config(c)) => {
                e.cfg = c;
                deadline = None;
                e.flush(true);
            }
            Some(Msg::Resync) => {
                let n = e.notes_event();
                e.em.emit(n);
                if let Some(c) = e.last_chord.clone() {
                    e.em.emit(c);
                }
            }
        }
    }
}
