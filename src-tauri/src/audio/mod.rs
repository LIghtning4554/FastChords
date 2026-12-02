//! Audio output: device list, a cpal stream on its own thread, and the MIDI→audio ring.
//!
//! The cpal `Stream` is `!Send`, so a dedicated thread owns it and is driven by [`AudioCmd`]s. The thread blocks on
//! `recv`, so nothing runs while audio is disabled. The render callback never allocates or locks.
use crate::midi::parser::MidiMsg;
use crate::vst::host::{Instrument, PluginHandle};
use std::path::{Path, PathBuf};
use crate::pipeline::{Emitter, Event};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, FromSample, SampleFormat, SizedSample, Stream, StreamConfig, SupportedBufferSize};
use rtrb::{Consumer, Producer, RingBuffer};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Serialize)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

pub fn list_devices() -> Vec<AudioDeviceInfo> {
    let host = cpal::default_host();
    let default_id = host.default_output_device().and_then(|d| d.id().ok()).map(|i| i.to_string());
    let Ok(devs) = host.output_devices() else { return Vec::new() };
    devs.filter_map(|d| {
        let id = d.id().ok()?.to_string();
        let name = d.description().ok().map(|x| x.name().to_string()).unwrap_or_else(|| id.clone());
        Some(AudioDeviceInfo { is_default: default_id.as_deref() == Some(&id), id, name })
    })
    .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioCfg {
    pub enabled: bool,
    pub device: Option<String>,
    pub buffer: u32,
    pub volume: f32,
    /// (module path, class id hex) of the selected instrument
    pub instrument: Option<(String, String)>,
}

pub enum AudioCmd {
    Configure(AudioCfg),
    /// Persist the plugin's current state (sound/preset); replies when done.
    SaveState(Option<Sender<()>>),
    /// Short A4 beep to verify the output path.
    Tone,
    /// Re-list devices and re-send status.
    Refresh,
    /// Log and reset the peak output level (diagnostics).
    Peak,
    /// User picked a different instrument: forget the crash guard so it can be retried.
    ClearGuard,
    Failed(String),
}

/// Slot the MIDI callback pushes into; `None` while the audio engine is stopped.
pub type MidiSlot = Arc<Mutex<Option<Producer<MidiMsg>>>>;

/// Control-side handle of the loaded plugin (state, GUI). Cleared before the instrument is retired.
pub type SharedHandle = Arc<Mutex<Option<PluginHandle>>>;

#[derive(Clone)]
pub struct AudioHandle {
    tx: Sender<AudioCmd>,
    pub midi_slot: MidiSlot,
    pub plugin: SharedHandle,
}

impl AudioHandle {
    pub fn send(&self, c: AudioCmd) {
        let _ = self.tx.send(c);
    }

    /// Feed a MIDI message to the sound path (same ring the MIDI callback uses). Used by self-tests.
    pub fn push_midi(&self, m: MidiMsg) {
        if let Ok(mut g) = self.midi_slot.lock() {
            if let Some(p) = g.as_mut() {
                let _ = p.push(m);
            }
        }
    }
}

/// Hands instruments between the control thread and the audio callback without blocking either.
#[derive(Default)]
struct Handoff {
    incoming: Mutex<Option<Box<Instrument>>>,
    outgoing: Mutex<Option<Box<Instrument>>>,
    unload: AtomicBool,
}

const MAX_BLOCK: usize = 4096;
const MIDI_BATCH: usize = 512;

#[derive(Default)]
struct Shared {
    volume: AtomicU32,
    tone_req: AtomicBool,
    midi_events: AtomicU64,
    callback_frames: AtomicU32,
    /// Peak output level since last read (f32 bits), for diagnostics.
    peak: AtomicU32,
    /// Callbacks that took longer than the audio they produced (glitches).
    xruns: AtomicU32,
    /// Highest callback time / buffer time seen since the last status report, in percent.
    load_pct: AtomicU32,
    /// Total time spent inside the callback and number of callbacks (average cost = busy_ns / callbacks).
    busy_ns: AtomicU64,
    callbacks: AtomicU64,
}

impl Shared {
    fn set_volume(&self, v: f32) {
        self.volume.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
    fn volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Ordering::Relaxed))
    }
}

/// Decaying sine beep. Pure so it can be unit-tested without a sound card.
#[derive(Default)]
pub struct Tone {
    pub remaining: u32,
    total: u32,
    phase: f32,
}

impl Tone {
    pub fn start(&mut self, sample_rate: u32) {
        self.total = (sample_rate as f32 * 0.7) as u32;
        self.remaining = self.total;
        self.phase = 0.0;
    }
    pub fn next(&mut self, sample_rate: u32) -> f32 {
        if self.remaining == 0 {
            return 0.0;
        }
        let pos = self.total - self.remaining;
        self.remaining -= 1;
        let attack = (sample_rate / 200).max(1); // 5 ms
        let env = if pos < attack { pos as f32 / attack as f32 } else { self.remaining as f32 / self.total as f32 };
        self.phase += 440.0 / sample_rate as f32;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        (self.phase * std::f32::consts::TAU).sin() * env * 0.5
    }
}

/// Silence everything: all-sound-off, all-notes-off and pedal-up on every channel.
pub fn all_notes_off(slot: &MidiSlot) {
    if let Ok(mut g) = slot.lock() {
        if let Some(p) = g.as_mut() {
            for ch in 0..16u8 {
                let _ = p.push(MidiMsg::Cc { ch, cc: 64, value: 0 });
                let _ = p.push(MidiMsg::Cc { ch, cc: 120, value: 0 });
                let _ = p.push(MidiMsg::Cc { ch, cc: 123, value: 0 });
            }
        }
    }
}

fn state_file(dir: &Path, cid: &str) -> PathBuf {
    dir.join(format!("{}.bin", cid.chars().filter(|c| c.is_ascii_hexdigit()).collect::<String>()))
}

fn save_state(plugin: &SharedHandle, dir: &Path, key: &Option<(String, String)>) {
    let (Some((_, cid)), Ok(g)) = (key, plugin.lock()) else { return };
    if let Some(bytes) = g.as_ref().and_then(|h| h.save_state()) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(state_file(dir, cid), bytes);
        crate::dlog!("plugin state saved ({} bytes)", state_file(dir, cid).metadata().map_or(0, |m| m.len()));
    }
}

/// Close the plugin window, save state and drop the control handle, so the instrument can be torn down safely.
fn retire(plugin: &SharedHandle, dir: &Path, key: &Option<(String, String)>, on_retire: &Arc<dyn Fn() + Send + Sync>) {
    on_retire();
    save_state(plugin, dir, key);
    plugin.lock().unwrap().take();
    let _ = std::fs::remove_file(dir.join("vst-active.lock"));
}

pub fn spawn(em: Emitter, state_dir: PathBuf, on_retire: Arc<dyn Fn() + Send + Sync>) -> AudioHandle {
    let (tx, rx) = mpsc::channel::<AudioCmd>();
    let slot: MidiSlot = Arc::new(Mutex::new(None));
    let plugin: SharedHandle = Arc::new(Mutex::new(None));
    let handle = AudioHandle { tx: tx.clone(), midi_slot: slot.clone(), plugin: plugin.clone() };
    std::thread::Builder::new()
        .name("audio-ctl".into())
        .spawn(move || {
            let shared = Arc::new(Shared::default());
            let handoff = Arc::new(Handoff::default());
            let mut loaded_key: Option<(String, String)> = None;
            let mut inst_name: Option<String> = None;
            let mut inst_error: Option<String> = None;
            let mut loading = false;
            let guard_path = state_dir.join("vst-active.lock");
            // A leftover marker means ChordLive died while a plugin was loaded: don't auto-load it again.
            let mut crashed_cid: Option<String> = std::fs::read_to_string(&guard_path).ok().map(|s| s.trim().to_string());
            let _ = std::fs::remove_file(&guard_path);
            let mut retry_at: Option<Instant> = None;
            let mut stream: Option<(Stream, Info)> = None;
            let mut cur: Option<AudioCfg> = None;
            let mut report_at: Option<Instant> = None;
            let mut last_error: Option<String> = None;
            loop {
                let wake = match (report_at, retry_at) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
                let cmd = match wake {
                    None => match rx.recv() {
                        Ok(c) => Some(c),
                        Err(_) => return,
                    },
                    Some(t) => match rx.recv_timeout(t.saturating_duration_since(Instant::now())) {
                        Ok(c) => Some(c),
                        Err(mpsc::RecvTimeoutError::Timeout) => None,
                        Err(_) => return,
                    },
                };
                let mut announce = false;
                match cmd {
                    None => {
                        if retry_at.map_or(false, |t| t <= Instant::now()) {
                            // Audio device was lost / unavailable: try again (e.g. headphones plugged back in).
                            retry_at = None;
                            if let Some(c) = cur.clone() {
                                if c.enabled && stream.is_none() {
                                    let _ = tx.send(AudioCmd::Configure(c));
                                }
                            }
                        } else {
                            // Stream has been running a moment: the observed callback size is the real buffer.
                            report_at = None;
                            announce = true;
                        }
                    }
                    Some(AudioCmd::Configure(cfg)) => {
                        shared.set_volume(cfg.volume);
                        let restart = match (&cur, &stream) {
                            (Some(c), Some(_)) => c.device != cfg.device || c.buffer != cfg.buffer || !cfg.enabled,
                            (_, None) => cfg.enabled,
                            _ => false,
                        };
                        let had_stream = stream.is_some();
                        if restart || (!cfg.enabled && had_stream) {
                            retire(&plugin, &state_dir, &loaded_key, &on_retire);
                            stream = None;
                            *slot.lock().unwrap() = None;
                            crate::dlog!("audio stopped");
                        }
                        if cfg.enabled && stream.is_none() {
                            loaded_key = None; // new stream (new sample rate): instrument must be reloaded
                            match start(&cfg, &shared, &handoff, &slot, &tx) {
                                Ok(s) => {
                                    last_error = None;
                                    crate::dlog!("audio started: {} @ {} Hz", s.1.device, s.1.sample_rate);
                                    stream = Some(s);
                                    report_at = Some(Instant::now() + Duration::from_millis(400));
                                }
                                Err(e) => {
                                    crate::dlog!("audio start failed: {e}");
                                    last_error = Some(e);
                                    retry_at = Some(Instant::now() + Duration::from_secs(2));
                                }
                            }
                        }
                        // (Re)load or unload the instrument to match the selection.
                        if stream.is_some() {
                            if cfg.instrument != loaded_key {
                                retire(&plugin, &state_dir, &loaded_key, &on_retire);
                                match cfg.instrument.clone() {
                                    None => {
                                        handoff.unload.store(true, Ordering::Relaxed);
                                        inst_name = None;
                                        inst_error = None;
                                        loaded_key = None;
                                    }
                                    Some((_, cid)) if crashed_cid.as_deref() == Some(cid.as_str()) => {
                                        inst_error = Some("ChordLive closed unexpectedly while this plugin was loaded, so it was not reloaded. Pick it again to retry.".into());
                                        inst_name = None;
                                        loaded_key = None;
                                    }
                                    Some((path, cid)) => {
                                        let _ = std::fs::create_dir_all(&state_dir);
                                        let _ = std::fs::write(&guard_path, &cid);
                                        loading = true;
                                        emit_status(&em, &stream, &shared, &last_error, &inst_name, &inst_error, loading);
                                        let sr = stream.as_ref().map_or(48000, |s| s.1.sample_rate) as f64;
                                        match Instrument::load(std::path::Path::new(&path), &cid, sr, MAX_BLOCK, std::fs::read(state_file(&state_dir, &cid)).ok().as_deref()) {
                                            Ok(i) => {
                                                crate::dlog!("instrument loaded: {} ({} MIDI controllers mapped)", i.name, i.mapped_controllers());
                                                inst_name = Some(i.name.clone());
                                                inst_error = None;
                                                *plugin.lock().unwrap() = Some(i.handle());
                                                *handoff.incoming.lock().unwrap() = Some(Box::new(i));
                                                loaded_key = cfg.instrument.clone();
                                            }
                                            Err(e) => {
                                                crate::dlog!("instrument load failed: {e}");
                                                inst_error = Some(e);
                                                inst_name = None;
                                                loaded_key = None;
                                            }
                                        }
                                        loading = false;
                                        if loaded_key.is_none() {
                                            let _ = std::fs::remove_file(&guard_path); // load failed cleanly (no crash)
                                        }
                                    }
                                }
                            }
                        } else {
                            inst_name = None;
                        }
                        // Free instruments the audio callback has retired (never drop plugins on the audio thread).
                        handoff.outgoing.lock().unwrap().take();
                        cur = Some(cfg);
                        announce = true;
                    }
                    Some(AudioCmd::ClearGuard) => crashed_cid = None,
                    Some(AudioCmd::Peak) => {
                        crate::dlog!(
                            "audio peak {:.4} (midi events {}, callback {} frames, load {}%, xruns {}, avg callback {:.1} us over {} callbacks)",
                            f32::from_bits(shared.peak.swap(0, Ordering::Relaxed)),
                            shared.midi_events.load(Ordering::Relaxed),
                            shared.callback_frames.load(Ordering::Relaxed),
                            shared.load_pct.load(Ordering::Relaxed),
                            shared.xruns.load(Ordering::Relaxed),
                            shared.busy_ns.load(Ordering::Relaxed) as f64 / shared.callbacks.load(Ordering::Relaxed).max(1) as f64 / 1000.0,
                            shared.callbacks.load(Ordering::Relaxed)
                        );
                    }
                    Some(AudioCmd::Tone) => shared.tone_req.store(true, Ordering::Relaxed),
                    Some(AudioCmd::Refresh) => {
                        em.emit(Event::AudioDevices { devices: list_devices() });
                        announce = true;
                    }
                    Some(AudioCmd::SaveState(reply)) => {
                        save_state(&plugin, &state_dir, &loaded_key);
                        if reply.is_some() {
                            let _ = std::fs::remove_file(&guard_path); // clean shutdown
                        }
                        if let Some(r) = reply {
                            let _ = r.send(());
                        }
                    }
                    Some(AudioCmd::Failed(e)) => {
                        // Device unplugged / stream error: stop cleanly and tell the UI.
                        retire(&plugin, &state_dir, &loaded_key, &on_retire);
                        loaded_key = None;
                        stream = None;
                        *slot.lock().unwrap() = None;
                        last_error = Some(e);
                        announce = true;
                    }
                }
                if announce {
                    emit_status(&em, &stream, &shared, &last_error, &inst_name, &inst_error, loading);
                }
            }
        })
        .expect("spawn audio thread");
    handle
}

/// Plugins (and our own mixing) can slow down badly on denormal floats; flush them to zero.
#[inline]
fn flush_denormals() {
    #[cfg(target_arch = "x86_64")]
    #[allow(deprecated)]
    unsafe {
        use std::arch::x86_64::{_mm_getcsr, _mm_setcsr};
        _mm_setcsr(_mm_getcsr() | 0x8040);
    }
}

fn emit_status(
    em: &Emitter,
    stream: &Option<(Stream, Info)>,
    shared: &Shared,
    error: &Option<String>,
    instrument: &Option<String>,
    instrument_error: &Option<String>,
    loading: bool,
) {
    let frames = shared.callback_frames.load(Ordering::Relaxed);
    let info = stream.as_ref().map(|s| &s.1);
    let buffer_frames = if frames > 0 { Some(frames) } else { info.and_then(|i| i.requested_buffer) };
    em.emit(Event::Audio {
        running: stream.is_some(),
        device: info.map(|i| i.device.clone()),
        sample_rate: info.map(|i| i.sample_rate),
        buffer_frames,
        latency_ms: info.zip(buffer_frames).map(|(i, f)| f as f32 * 1000.0 / i.sample_rate as f32),
        error: error.clone(),
        instrument: instrument.clone(),
        instrument_error: instrument_error.clone(),
        loading,
        xruns: shared.xruns.load(Ordering::Relaxed),
        cpu_load_pct: shared.load_pct.swap(0, Ordering::Relaxed),
        avg_callback_us: (shared.busy_ns.load(Ordering::Relaxed) as f64 / shared.callbacks.load(Ordering::Relaxed).max(1) as f64 / 1000.0) as f32,
    });
}

struct Info {
    device: String,
    sample_rate: u32,
    requested_buffer: Option<u32>,
}

fn start(cfg: &AudioCfg, shared: &Arc<Shared>, handoff: &Arc<Handoff>, slot: &MidiSlot, tx: &Sender<AudioCmd>) -> Result<(Stream, Info), String> {
    let host = cpal::default_host();
    let device = match &cfg.device {
        Some(id) => host
            .output_devices()
            .map_err(|e| e.to_string())?
            .find(|d| d.id().map_or(false, |i| i.to_string() == *id))
            .ok_or_else(|| "selected output device not found".to_string())?,
        None => host.default_output_device().ok_or_else(|| "no audio output device".to_string())?,
    };
    let name = device.description().map(|d| d.name().to_string()).unwrap_or_default();
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let mut config: StreamConfig = supported.config();
    let mut requested = None;
    if let SupportedBufferSize::Range { min, max } = supported.buffer_size() {
        let f = cfg.buffer.clamp(*min, *max);
        config.buffer_size = BufferSize::Fixed(f);
        requested = Some(f);
    }
    let sr = config.sample_rate;
    let (prod, cons) = RingBuffer::<MidiMsg>::new(1024);
    shared.callback_frames.store(0, Ordering::Relaxed);
    let sh = shared.clone();
    let ho = handoff.clone();
    let err_tx = tx.clone();
    let on_err = move |e: cpal::Error| {
        let _ = err_tx.send(AudioCmd::Failed(format!("audio device error: {e}")));
    };
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, &config, sh, ho, cons, on_err),
        SampleFormat::I16 => build::<i16>(&device, &config, sh, ho, cons, on_err),
        SampleFormat::U16 => build::<u16>(&device, &config, sh, ho, cons, on_err),
        SampleFormat::I32 => build::<i32>(&device, &config, sh, ho, cons, on_err),
        f => Err(format!("unsupported sample format {f:?}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    *slot.lock().unwrap() = Some(prod);
    Ok((stream, Info { device: name, sample_rate: sr, requested_buffer: requested }))
}

fn build<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    shared: Arc<Shared>,
    handoff: Arc<Handoff>,
    mut midi: Consumer<MidiMsg>,
    on_err: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let sr = config.sample_rate;
    let mut tone = Tone::default();
    let mut inst: Option<Box<Instrument>> = None;
    let mut msgs: Vec<MidiMsg> = Vec::with_capacity(MIDI_BATCH);
    let mut left = vec![0.0f32; MAX_BLOCK];
    let mut right = vec![0.0f32; MAX_BLOCK];
    device
        .build_output_stream::<T, _, _>(
            *config,
            move |data: &mut [T], _| {
                let started = Instant::now();
                flush_denormals();
                shared.callback_frames.store((data.len() / channels) as u32, Ordering::Relaxed);
                if shared.tone_req.swap(false, Ordering::Relaxed) {
                    tone.start(sr);
                }
                // Instrument hand-off (try_lock only: the audio thread never waits).
                if let Ok(mut g) = handoff.incoming.try_lock() {
                    if let Some(new) = g.take() {
                        if let Some(old) = inst.replace(new) {
                            if let Ok(mut o) = handoff.outgoing.try_lock() {
                                *o = Some(old);
                            }
                        }
                    }
                }
                if handoff.unload.swap(false, Ordering::Relaxed) {
                    if let Some(old) = inst.take() {
                        if let Ok(mut o) = handoff.outgoing.try_lock() {
                            *o = Some(old);
                        }
                    }
                }
                msgs.clear();
                while let Ok(m) = midi.pop() {
                    shared.midi_events.fetch_add(1, Ordering::Relaxed);
                    if msgs.len() < MIDI_BATCH {
                        msgs.push(m);
                    }
                }
                let vol = shared.volume();
                let frames = data.len() / channels;
                let mut peak = 0.0f32;
                let mut done = 0;
                while done < frames {
                    let n = (frames - done).min(MAX_BLOCK);
                    match inst.as_mut() {
                        Some(i) => i.process(if done == 0 { &msgs } else { &[] }, &mut left[..n], &mut right[..n]),
                        None => {
                            left[..n].fill(0.0);
                            right[..n].fill(0.0);
                        }
                    }
                    for k in 0..n {
                        let t = tone.next(sr);
                        let (l, r) = ((left[k] + t) * vol, (right[k] + t) * vol);
                        peak = peak.max(l.abs()).max(r.abs());
                        let frame = &mut data[(done + k) * channels..(done + k + 1) * channels];
                        for (c, out) in frame.iter_mut().enumerate() {
                            *out = match c {
                                0 => T::from_sample(l),
                                1 => T::from_sample(r),
                                _ => T::from_sample(0.0),
                            };
                        }
                    }
                    done += n;
                }
                if peak > f32::from_bits(shared.peak.load(Ordering::Relaxed)) {
                    shared.peak.store(peak.to_bits(), Ordering::Relaxed);
                }
                let budget = frames as f32 / sr as f32;
                let used = started.elapsed().as_secs_f32();
                let pct = (used / budget * 100.0) as u32;
                shared.load_pct.fetch_max(pct, Ordering::Relaxed);
                shared.busy_ns.fetch_add((used * 1e9) as u64, Ordering::Relaxed);
                shared.callbacks.fetch_add(1, Ordering::Relaxed);
                if used > budget {
                    shared.xruns.fetch_add(1, Ordering::Relaxed);
                }
            },
            on_err,
            None,
        )
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_decays_and_ends() {
        let mut t = Tone::default();
        assert_eq!(t.next(48000), 0.0); // silent until started
        t.start(48000);
        let samples: Vec<f32> = (0..48000).map(|_| t.next(48000)).collect();
        assert!(samples.iter().any(|s| s.abs() > 0.2), "audible");
        assert!(samples.iter().all(|s| s.abs() <= 0.5 + 1e-6), "no clipping");
        let tail = samples[samples.len() - 100..].iter().fold(0.0f32, |a, s| a.max(s.abs()));
        assert!(tail < 0.001 && t.remaining == 0, "ends silent");
    }

    #[test]
    fn device_listing_does_not_panic_without_a_sound_card() {
        let _ = list_devices();
    }
}
