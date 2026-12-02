//! MIDI input: device enumeration, connection, hot-plug watcher.
pub mod note_state;
pub mod parser;

use crate::audio::MidiSlot;
use crate::pipeline::{Emitter, Event, Msg};
use midir::{MidiInput, MidiInputConnection};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// midir/WinMM/CoreMIDI offer no hot-plug callback, so one tiny thread re-lists ports.
const POLL: Duration = Duration::from_millis(1500);

#[derive(Default)]
struct Shared {
    desired: Option<String>,
    conn: Option<(String, MidiInputConnection<()>)>,
    ports: Vec<String>,
    last_error: Option<String>,
}

#[derive(Clone)]
pub struct MidiHub {
    shared: Arc<Mutex<Shared>>,
    wake: Arc<(Mutex<bool>, Condvar)>,
    channel: Arc<AtomicU8>,
    tx: Sender<Msg>,
    em: Emitter,
    audio: MidiSlot,
}

pub fn list_ports() -> Vec<String> {
    match MidiInput::new("ChordLive-list") {
        Ok(m) => m.ports().iter().filter_map(|p| m.port_name(p).ok()).collect(),
        Err(_) => Vec::new(),
    }
}

impl MidiHub {
    pub fn start(em: Emitter, tx: Sender<Msg>, audio: MidiSlot, desired: Option<String>, channel: u8) -> MidiHub {
        let hub = MidiHub {
            shared: Arc::new(Mutex::new(Shared { desired, ..Default::default() })),
            wake: Arc::new((Mutex::new(false), Condvar::new())),
            channel: Arc::new(AtomicU8::new(channel)),
            tx,
            em,
            audio,
        };
        let h = hub.clone();
        std::thread::Builder::new().name("midi-watch".into()).spawn(move || h.watch()).expect("spawn midi watcher");
        hub
    }

    pub fn set_channel(&self, c: u8) {
        self.channel.store(c.min(16), Ordering::Relaxed);
    }

    /// Choose a device (None = disconnect and stop auto-connecting).
    pub fn select(&self, name: Option<String>) {
        self.shared.lock().unwrap().desired = name;
        let (m, cv) = &*self.wake;
        *m.lock().unwrap() = true;
        cv.notify_one();
    }

    pub fn snapshot(&self) -> (Vec<String>, Event) {
        let s = self.shared.lock().unwrap();
        (s.ports.clone(), status_event(&s))
    }

    fn watch(&self) {
        loop {
            self.tick();
            let (m, cv) = &*self.wake;
            let mut woke = m.lock().unwrap();
            if !*woke {
                woke = cv.wait_timeout(woke, POLL).unwrap().0;
            }
            *woke = false;
        }
    }

    fn tick(&self) {
        let ports = list_ports();
        let mut s = self.shared.lock().unwrap();
        let mut status_changed = false;

        if s.ports != ports {
            crate::dlog!("midi ports: {:?}", ports);
            s.ports = ports.clone();
            self.em.emit(Event::Devices { devices: ports.clone() });
        }
        // Connected device vanished, or user chose another one.
        let drop_conn = match &s.conn {
            Some((name, _)) => !ports.contains(name) || s.desired.as_ref() != Some(name),
            None => false,
        };
        if drop_conn {
            if let Some((name, c)) = s.conn.take() {
                crate::dlog!("midi disconnected: {name}");
                c.close();
            }
            let _ = self.tx.send(Msg::Panic); // no stuck notes after unplugging
            crate::audio::all_notes_off(&self.audio);
            status_changed = true;
        }
        if s.conn.is_none() {
            if let Some(want) = s.desired.clone() {
                if ports.contains(&want) {
                    match self.connect(&want) {
                        Ok(c) => {
                            crate::dlog!("midi connected: {want}");
                            s.conn = Some((want, c));
                            s.last_error = None;
                            status_changed = true;
                        }
                        Err(e) => {
                            if s.last_error.as_deref() != Some(&e) {
                                crate::dlog!("midi connect failed: {e}");
                                s.last_error = Some(e);
                                status_changed = true;
                            }
                        }
                    }
                }
            } else if s.last_error.take().is_some() {
                status_changed = true;
            }
        }
        if status_changed {
            self.em.emit(status_event(&s));
        }
    }

    fn connect(&self, name: &str) -> Result<MidiInputConnection<()>, String> {
        let input = MidiInput::new("ChordLive").map_err(|e| e.to_string())?;
        let port = input
            .ports()
            .into_iter()
            .find(|p| input.port_name(p).map_or(false, |n| n == name))
            .ok_or_else(|| "device disappeared".to_string())?;
        let tx = self.tx.clone();
        let channel = self.channel.clone();
        let audio = self.audio.clone();
        input
            .connect(
                &port,
                "chordlive-in",
                move |_ts, bytes, _| {
                    let at = Instant::now();
                    let ch = channel.load(Ordering::Relaxed);
                    // Sound path first: the instrument must never wait for chord analysis.
                    if let Some(m) = parser::parse_all(bytes, ch) {
                        if let Ok(mut slot) = audio.try_lock() {
                            if let Some(p) = slot.as_mut() {
                                let _ = p.push(m);
                            }
                        }
                    }
                    if let Some(ev) = parser::parse(bytes, ch) {
                        let _ = tx.send(Msg::Midi(at, ev));
                    }
                },
                (),
            )
            .map_err(|e| format!("{e} (is another app using this device?)"))
    }
}

fn status_event(s: &Shared) -> Event {
    Event::Status {
        connected: s.conn.is_some(),
        device: s.conn.as_ref().map(|c| c.0.clone()).or_else(|| s.desired.clone()),
        error: s.last_error.clone(),
    }
}
