//! A loaded VST3 instrument: setup, MIDI → events/parameters, and block processing.
//! `process` is real-time safe: no allocation, locks or blocking, only preallocated buffers and plugin calls.
use super::module::Module;
use super::stream::MemStream;
use crate::midi::parser::MidiMsg;
use rtrb::{Consumer, Producer, RingBuffer};
use std::cell::{Cell, UnsafeCell};
use std::ffi::{c_char, c_void};
use std::path::Path;
use std::sync::{Arc, Mutex};
use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{Class, ComPtr, ComWrapper, Interface};

// ---------------------------------------------------------------- host-side COM objects

struct HostApp;
impl Class for HostApp {
    type Interfaces = (IHostApplication,);
}
impl IHostApplicationTrait for HostApp {
    unsafe fn getName(&self, name: *mut String128) -> tresult {
        let n = &mut *name;
        let s: Vec<u16> = "ChordLive".encode_utf16().collect();
        n[..s.len()].copy_from_slice(&s);
        n[s.len()] = 0;
        kResultOk
    }
    unsafe fn createInstance(&self, _cid: *mut TUID, _iid: *mut TUID, obj: *mut *mut c_void) -> tresult {
        if !obj.is_null() {
            *obj = std::ptr::null_mut();
        }
        kNotImplemented
    }
}

/// Receives parameter edits made in the plugin's own GUI; they are forwarded to the processor on the next block.
struct Handler {
    tx: Mutex<Producer<(u32, f64)>>,
}
impl Class for Handler {
    type Interfaces = (IComponentHandler,);
}
impl IComponentHandlerTrait for Handler {
    unsafe fn beginEdit(&self, _id: ParamID) -> tresult {
        kResultOk
    }
    unsafe fn performEdit(&self, id: ParamID, value: ParamValue) -> tresult {
        if let Ok(mut tx) = self.tx.lock() {
            let _ = tx.push((id, value));
        }
        kResultOk
    }
    unsafe fn endEdit(&self, _id: ParamID) -> tresult {
        kResultOk
    }
    unsafe fn restartComponent(&self, _flags: int32) -> tresult {
        kResultOk
    }
}

struct EventList {
    v: UnsafeCell<Vec<Event>>,
    cap: usize,
}
unsafe impl Send for EventList {}
unsafe impl Sync for EventList {}
impl Class for EventList {
    type Interfaces = (IEventList,);
}
impl EventList {
    fn new(cap: usize) -> ComWrapper<EventList> {
        ComWrapper::new(EventList { v: UnsafeCell::new(Vec::with_capacity(cap)), cap })
    }
    unsafe fn clear(&self) {
        (*self.v.get()).clear();
    }
    unsafe fn push(&self, e: Event) {
        let v = &mut *self.v.get();
        if v.len() < self.cap {
            v.push(e);
        }
    }
}
impl IEventListTrait for EventList {
    unsafe fn getEventCount(&self) -> int32 {
        (&*self.v.get()).len() as int32
    }
    unsafe fn getEvent(&self, index: int32, e: *mut Event) -> tresult {
        match (&*self.v.get()).get(index as usize) {
            Some(ev) => {
                *e = *ev;
                kResultOk
            }
            None => kInvalidArgument,
        }
    }
    unsafe fn addEvent(&self, e: *mut Event) -> tresult {
        self.push(*e);
        kResultOk
    }
}

const QUEUE_POINTS: usize = 4;
struct ParamQueue {
    id: Cell<u32>,
    n: Cell<usize>,
    pts: UnsafeCell<[(i32, f64); QUEUE_POINTS]>,
}
unsafe impl Send for ParamQueue {}
unsafe impl Sync for ParamQueue {}
impl Class for ParamQueue {
    type Interfaces = (IParamValueQueue,);
}
impl IParamValueQueueTrait for ParamQueue {
    unsafe fn getParameterId(&self) -> ParamID {
        self.id.get()
    }
    unsafe fn getPointCount(&self) -> int32 {
        self.n.get() as int32
    }
    unsafe fn getPoint(&self, index: int32, offset: *mut int32, value: *mut ParamValue) -> tresult {
        if index < 0 || index as usize >= self.n.get() {
            return kInvalidArgument;
        }
        let (o, v) = (*self.pts.get())[index as usize];
        *offset = o;
        *value = v;
        kResultOk
    }
    unsafe fn addPoint(&self, offset: int32, value: ParamValue, index: *mut int32) -> tresult {
        let n = self.n.get();
        if n >= QUEUE_POINTS {
            return kResultFalse;
        }
        (*self.pts.get())[n] = (offset, value);
        self.n.set(n + 1);
        if !index.is_null() {
            *index = n as int32;
        }
        kResultOk
    }
}

const MAX_PARAMS: usize = 64;
struct ParamChanges {
    queues: Vec<ComWrapper<ParamQueue>>,
    n: Cell<usize>,
}
unsafe impl Send for ParamChanges {}
unsafe impl Sync for ParamChanges {}
impl Class for ParamChanges {
    type Interfaces = (IParameterChanges,);
}
impl ParamChanges {
    fn new() -> ComWrapper<ParamChanges> {
        let queues = (0..MAX_PARAMS)
            .map(|_| ComWrapper::new(ParamQueue { id: Cell::new(0), n: Cell::new(0), pts: UnsafeCell::new([(0, 0.0); QUEUE_POINTS]) }))
            .collect();
        ComWrapper::new(ParamChanges { queues, n: Cell::new(0) })
    }
    fn reset(&self) {
        self.n.set(0);
    }
    /// Set (or overwrite) the value of `id` for this block.
    fn set(&self, id: u32, value: f64) {
        let n = self.n.get();
        for q in &self.queues[..n] {
            if q.id.get() == id {
                unsafe { (*q.pts.get())[0] = (0, value) };
                q.n.set(1);
                return;
            }
        }
        if n < MAX_PARAMS {
            let q = &self.queues[n];
            q.id.set(id);
            unsafe { (*q.pts.get())[0] = (0, value) };
            q.n.set(1);
            self.n.set(n + 1);
        }
    }
}
impl IParameterChangesTrait for ParamChanges {
    unsafe fn getParameterCount(&self) -> int32 {
        self.n.get() as int32
    }
    unsafe fn getParameterData(&self, index: int32) -> *mut IParamValueQueue {
        if index < 0 || index as usize >= self.n.get() {
            return std::ptr::null_mut();
        }
        self.queues[index as usize].as_com_ref::<IParamValueQueue>().map_or(std::ptr::null_mut(), |r| r.as_ptr())
    }
    unsafe fn addParameterData(&self, id: *const ParamID, index: *mut int32) -> *mut IParamValueQueue {
        let id = *id;
        let n = self.n.get();
        for (i, q) in self.queues[..n].iter().enumerate() {
            if q.id.get() == id {
                if !index.is_null() {
                    *index = i as int32;
                }
                return q.as_com_ref::<IParamValueQueue>().map_or(std::ptr::null_mut(), |r| r.as_ptr());
            }
        }
        if n >= MAX_PARAMS {
            return std::ptr::null_mut();
        }
        let q = &self.queues[n];
        q.id.set(id);
        q.n.set(0);
        self.n.set(n + 1);
        if !index.is_null() {
            *index = n as int32;
        }
        q.as_com_ref::<IParamValueQueue>().map_or(std::ptr::null_mut(), |r| r.as_ptr())
    }
}

// ---------------------------------------------------------------- the instrument

const CTRL_AFTERTOUCH: usize = 128;
const CTRL_PITCHBEND: usize = 129;
const CTRLS: usize = 130; // VST3 controller numbers 0..=129 (128 = aftertouch, 129 = pitch bend)
const NO_PARAM: u32 = u32::MAX;
const MAX_EVENTS: usize = 512;

/// Control-side view of a loaded plugin (state, GUI). Must be dropped **before** the [`Instrument`] is retired.
pub struct PluginHandle {
    pub controller: Option<ComPtr<IEditController>>,
    pub component: ComPtr<IComponent>,
    pub separate_controller: bool,
    #[allow(dead_code)] // used by the Windows editor window
    pub name: String,
    /// Keeps the library loaded while the control side holds COM pointers.
    pub _module: Arc<Module>,
}
unsafe impl Send for PluginHandle {}
unsafe impl Sync for PluginHandle {}

const STATE_MAGIC: &[u8; 4] = b"CLS1";

fn read_stream(f: impl FnOnce(*mut IBStream) -> tresult) -> Option<Vec<u8>> {
    let st = MemStream::new(Vec::new());
    let p = st.as_com_ref::<IBStream>()?.as_ptr();
    if f(p) == kResultOk {
        Some(st.bytes())
    } else {
        None
    }
}

impl PluginHandle {
    /// Serialize processor + controller state (as saved by the plugin itself).
    pub fn save_state(&self) -> Option<Vec<u8>> {
        let comp = unsafe { read_stream(|p| self.component.getState(p))? };
        let ctrl = match (&self.controller, self.separate_controller) {
            (Some(c), true) => unsafe { read_stream(|p| c.getState(p)) }.unwrap_or_default(),
            _ => Vec::new(),
        };
        let mut out = STATE_MAGIC.to_vec();
        out.extend((comp.len() as u32).to_le_bytes());
        out.extend(comp);
        out.extend((ctrl.len() as u32).to_le_bytes());
        out.extend(ctrl);
        Some(out)
    }
}

fn split_state(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let rest = bytes.strip_prefix(STATE_MAGIC)?;
    let n = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
    let comp = rest.get(4..4 + n)?;
    let rest = &rest[4 + n..];
    let m = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
    Some((comp, rest.get(4..4 + m)?))
}

fn restore_state(component: &ComPtr<IComponent>, controller: Option<&ComPtr<IEditController>>, separate: bool, bytes: &[u8]) {
    let Some((comp, ctrl)) = split_state(bytes) else { return };
    unsafe {
        let st = MemStream::new(comp.to_vec());
        let Some(r) = st.as_com_ref::<IBStream>() else { return };
        component.setState(r.as_ptr());
        if let Some(c) = controller {
            st.rewind();
            c.setComponentState(r.as_ptr());
            if separate && !ctrl.is_empty() {
                let cs = MemStream::new(ctrl.to_vec());
                if let Some(cr) = cs.as_com_ref::<IBStream>() {
                    c.setState(cr.as_ptr());
                }
            }
        }
    }
}

pub struct Instrument {
    // Fields drop in declaration order: COM objects first, the module (library) last.
    controller: Option<ComPtr<IEditController>>,
    conn: Option<(ComPtr<IConnectionPoint>, ComPtr<IConnectionPoint>)>,
    processor: ComPtr<IAudioProcessor>,
    component: ComPtr<IComponent>,
    separate_controller: bool,
    in_events: ComWrapper<EventList>,
    out_events: ComWrapper<EventList>,
    in_params: ComWrapper<ParamChanges>,
    out_params: ComWrapper<ParamChanges>,
    handler: ComWrapper<Handler>,
    host: ComWrapper<HostApp>,
    edits: Consumer<(u32, f64)>,
    midi_map: Vec<u32>,
    /// Sounding notes per channel (bitset), so all-notes-off can release them even if the plugin ignores CC123.
    active: [u128; 16],
    bufs: [Vec<f32>; 2],
    out_channels: usize,
    max_block: usize,
    sample_rate: f64,
    position: i64,
    pub name: String,
    module: Arc<Module>,
}

// The instrument is created on a control thread and then used only by the audio thread.
unsafe impl Send for Instrument {}

fn tuid_from_hex(hex: &str) -> Option<[c_char; 16]> {
    if hex.len() != 32 {
        return None;
    }
    let mut out = [0 as c_char; 16];
    for i in 0..16 {
        out[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()? as c_char;
    }
    Some(out)
}

fn ok(r: tresult, what: &str) -> Result<(), String> {
    if r == kResultOk {
        Ok(())
    } else {
        Err(format!("{what} failed ({r:#x})"))
    }
}

unsafe fn create<I: Interface>(module: &Module, cid: &[c_char; 16]) -> Result<ComPtr<I>, String> {
    let mut obj: *mut c_void = std::ptr::null_mut();
    let iid = I::IID;
    let r = module.factory().createInstance(cid.as_ptr(), iid.as_ptr() as *const c_char, &mut obj);
    if r != kResultOk || obj.is_null() {
        return Err(format!("cannot create plugin object ({r:#x})"));
    }
    ComPtr::from_raw(obj as *mut I).ok_or_else(|| "plugin returned null".to_string())
}

impl Instrument {
    pub fn load(path: &Path, cid_hex: &str, sample_rate: f64, max_block: usize, state: Option<&[u8]>) -> Result<Instrument, String> {
        let cid = tuid_from_hex(cid_hex).ok_or("bad class id")?;
        let module = Arc::new(Module::load(path)?);
        let name = module
            .classes(path)
            .into_iter()
            .find(|c| c.cid.eq_ignore_ascii_case(cid_hex))
            .map(|c| c.name)
            .ok_or("class not found in plugin")?;
        unsafe {
            let host = ComWrapper::new(HostApp);
            let host_ptr = host.as_com_ref::<FUnknown>().ok_or("host iface")?.as_ptr();

            let component: ComPtr<IComponent> = create(&module, &cid)?;
            let base = component.cast::<IPluginBase>().ok_or("plugin has no IPluginBase")?;
            ok(base.initialize(host_ptr), "component initialize")?;
            let processor = component.cast::<IAudioProcessor>().ok_or("plugin has no IAudioProcessor")?;

            // Edit controller: either the component itself or a separate class.
            let (controller, separate) = match component.cast::<IEditController>() {
                Some(c) => (Some(c), false),
                None => {
                    let mut ccid: TUID = [0; 16];
                    if component.getControllerClassId(&mut ccid) == kResultOk {
                        match create::<IEditController>(&module, &ccid) {
                            Ok(c) => {
                                let cb = c.cast::<IPluginBase>().ok_or("controller has no IPluginBase")?;
                                ok(cb.initialize(host_ptr), "controller initialize")?;
                                (Some(c), true)
                            }
                            Err(_) => (None, false),
                        }
                    } else {
                        (None, false)
                    }
                }
            };

            let mut conn = None;
            if separate {
                if let (Some(a), Some(b)) = (component.cast::<IConnectionPoint>(), controller.as_ref().and_then(|c| c.cast::<IConnectionPoint>())) {
                    a.connect(b.as_ptr());
                    b.connect(a.as_ptr());
                    conn = Some((a, b));
                }
            }

            let (htx, hrx) = RingBuffer::<(u32, f64)>::new(256);
            let handler = ComWrapper::new(Handler { tx: Mutex::new(htx) });
            let mut midi_map = vec![NO_PARAM; 16 * CTRLS];
            if let Some(c) = &controller {
                c.setComponentHandler(handler.as_com_ref::<IComponentHandler>().ok_or("handler iface")?.as_ptr());
                if separate {
                    // Sync controller with the processor's initial state.
                    let st = MemStream::new(Vec::new());
                    let sp = st.as_com_ref::<IBStream>().ok_or("stream iface")?.as_ptr();
                    if component.getState(sp) == kResultOk {
                        st.rewind();
                        c.setComponentState(sp);
                    }
                }
                if let Some(mm) = c.cast::<IMidiMapping>() {
                    for ch in 0..16usize {
                        for ctrl in 0..CTRLS {
                            let mut id: ParamID = 0;
                            if mm.getMidiControllerAssignment(0, ch as i16, ctrl as i16, &mut id) == kResultTrue {
                                midi_map[ch * CTRLS + ctrl] = id;
                            }
                        }
                    }
                }
            }

            if let Some(bytes) = state {
                restore_state(&component, controller.as_ref(), separate, bytes);
            }

            // Buses: stereo main output (or whatever the plugin insists on), event input.
            let mut arr: SpeakerArrangement = SpeakerArr::kStereo;
            let _ = processor.setBusArrangements(std::ptr::null_mut(), 0, &mut arr, 1);
            let mut cur: SpeakerArrangement = 0;
            let out_channels = if processor.getBusArrangement(BusDirections_::kOutput as _, 0, &mut cur) == kResultOk && cur.count_ones() == 1 { 1 } else { 2 };
            for i in 0..component.getBusCount(MediaTypes_::kAudio as _, BusDirections_::kInput as _).max(0) {
                component.activateBus(MediaTypes_::kAudio as _, BusDirections_::kInput as _, i, 0);
            }
            ok(component.activateBus(MediaTypes_::kAudio as _, BusDirections_::kOutput as _, 0, 1), "activate output bus")?;
            component.activateBus(MediaTypes_::kEvent as _, BusDirections_::kInput as _, 0, 1);

            if processor.canProcessSampleSize(SymbolicSampleSizes_::kSample32 as _) != kResultOk {
                return Err("plugin does not support 32-bit float processing".into());
            }
            let mut setup = ProcessSetup {
                processMode: ProcessModes_::kRealtime as _,
                symbolicSampleSize: SymbolicSampleSizes_::kSample32 as _,
                maxSamplesPerBlock: max_block as int32,
                sampleRate: sample_rate,
            };
            ok(processor.setupProcessing(&mut setup), "setupProcessing")?;
            ok(component.setActive(1), "setActive")?;
            let _ = processor.setProcessing(1);

            Ok(Instrument {
                processor,
                component,
                controller,
                separate_controller: separate,
                conn,
                in_events: EventList::new(MAX_EVENTS),
                out_events: EventList::new(MAX_EVENTS),
                in_params: ParamChanges::new(),
                out_params: ParamChanges::new(),
                handler,
                host,
                edits: hrx,
                midi_map,
                active: [0; 16],
                bufs: [vec![0.0; max_block], vec![0.0; max_block]],
                out_channels,
                max_block,
                sample_rate,
                position: 0,
                name,
                module,
            })
        }
    }

    pub fn handle(&self) -> PluginHandle {
        PluginHandle {
            controller: self.controller.clone(),
            component: self.component.clone(),
            separate_controller: self.separate_controller,
            name: self.name.clone(),
            _module: self.module.clone(),
        }
    }

    /// Number of MIDI controllers the plugin maps to parameters (diagnostics / tests).
    pub fn mapped_controllers(&self) -> usize {
        self.midi_map.iter().filter(|&&id| id != NO_PARAM).count()
    }

    fn param(&self, ch: u8, ctrl: usize) -> Option<u32> {
        let id = self.midi_map[(ch as usize & 15) * CTRLS + ctrl];
        (id != NO_PARAM).then_some(id)
    }

    /// Render up to `max_block` frames into `left`/`right`.
    pub fn process(&mut self, msgs: &[MidiMsg], left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len()).min(self.max_block);
        if n == 0 {
            return;
        }
        unsafe {
            self.in_events.clear();
            self.out_events.clear();
            self.in_params.reset();
            self.out_params.reset();
            for m in msgs {
                match *m {
                    MidiMsg::NoteOn { ch, note, vel } => {
                        self.active[ch as usize & 15] |= 1u128 << (note & 127);
                        let mut e: Event = std::mem::zeroed();
                        e.r#type = Event_::EventTypes_::kNoteOnEvent as u16;
                        e.__field0.noteOn = NoteOnEvent { channel: ch as i16, pitch: note as i16, tuning: 0.0, velocity: vel as f32 / 127.0, length: 0, noteId: -1 };
                        self.in_events.push(e);
                    }
                    MidiMsg::NoteOff { ch, note, vel } => {
                        self.active[ch as usize & 15] &= !(1u128 << (note & 127));
                        let mut e: Event = std::mem::zeroed();
                        e.r#type = Event_::EventTypes_::kNoteOffEvent as u16;
                        e.__field0.noteOff = NoteOffEvent { channel: ch as i16, pitch: note as i16, velocity: vel as f32 / 127.0, noteId: -1, tuning: 0.0 };
                        self.in_events.push(e);
                    }
                    MidiMsg::PolyPressure { ch, note, pressure } => {
                        let mut e: Event = std::mem::zeroed();
                        e.r#type = Event_::EventTypes_::kPolyPressureEvent as u16;
                        e.__field0.polyPressure = PolyPressureEvent { channel: ch as i16, pitch: note as i16, pressure: pressure as f32 / 127.0, noteId: -1 };
                        self.in_events.push(e);
                    }
                    MidiMsg::Cc { ch, cc, value } => {
                        if cc == 120 || cc == 123 {
                            // All sound/notes off: release everything we know is sounding on this channel.
                            let bits = std::mem::take(&mut self.active[ch as usize & 15]);
                            for note in 0..128u8 {
                                if bits & (1u128 << note) != 0 {
                                    let mut e: Event = std::mem::zeroed();
                                    e.r#type = Event_::EventTypes_::kNoteOffEvent as u16;
                                    e.__field0.noteOff = NoteOffEvent { channel: ch as i16, pitch: note as i16, velocity: 0.0, noteId: -1, tuning: 0.0 };
                                    self.in_events.push(e);
                                }
                            }
                        }
                        if let Some(id) = self.param(ch, cc as usize) {
                            self.in_params.set(id, value as f64 / 127.0);
                        }
                    }
                    MidiMsg::PitchBend { ch, value } => {
                        if let Some(id) = self.param(ch, CTRL_PITCHBEND) {
                            self.in_params.set(id, (value as f64 + 8192.0) / 16383.0);
                        }
                    }
                    MidiMsg::ChannelPressure { ch, pressure } => {
                        if let Some(id) = self.param(ch, CTRL_AFTERTOUCH) {
                            self.in_params.set(id, pressure as f64 / 127.0);
                        }
                    }
                    // Program changes need IUnitInfo program lists; handled in a later milestone.
                    MidiMsg::ProgramChange { .. } => {}
                }
            }
            while let Ok((id, v)) = self.edits.pop() {
                self.in_params.set(id, v);
            }

            for b in &mut self.bufs {
                b[..n].fill(0.0);
            }
            let mut ptrs = [self.bufs[0].as_mut_ptr(), self.bufs[1].as_mut_ptr()];
            let mut bus = AudioBusBuffers {
                numChannels: self.out_channels as int32,
                silenceFlags: 0,
                __field0: AudioBusBuffers__type0 { channelBuffers32: ptrs.as_mut_ptr() },
            };
            let mut ctx: ProcessContext = std::mem::zeroed();
            ctx.state = (ProcessContext_::StatesAndFlags_::kPlaying | ProcessContext_::StatesAndFlags_::kTempoValid) as u32;
            ctx.sampleRate = self.sample_rate;
            ctx.projectTimeSamples = self.position;
            ctx.tempo = 120.0;
            let mut data = ProcessData {
                processMode: ProcessModes_::kRealtime as _,
                symbolicSampleSize: SymbolicSampleSizes_::kSample32 as _,
                numSamples: n as int32,
                numInputs: 0,
                numOutputs: 1,
                inputs: std::ptr::null_mut(),
                outputs: &mut bus,
                inputParameterChanges: self.in_params.as_com_ref::<IParameterChanges>().unwrap().as_ptr(),
                outputParameterChanges: self.out_params.as_com_ref::<IParameterChanges>().unwrap().as_ptr(),
                inputEvents: self.in_events.as_com_ref::<IEventList>().unwrap().as_ptr(),
                outputEvents: self.out_events.as_com_ref::<IEventList>().unwrap().as_ptr(),
                processContext: &mut ctx,
            };
            self.processor.process(&mut data);
            self.position += n as i64;
        }
        left[..n].copy_from_slice(&self.bufs[0][..n]);
        if self.out_channels == 1 {
            right[..n].copy_from_slice(&self.bufs[0][..n]);
        } else {
            right[..n].copy_from_slice(&self.bufs[1][..n]);
        }
    }
}

impl Drop for Instrument {
    fn drop(&mut self) {
        unsafe {
            let _ = self.processor.setProcessing(0);
            let _ = self.component.setActive(0);
            // Tear down in the order plugins expect: disconnect, release connection points,
            // terminate + release the controller, then terminate the component.
            if let Some((a, b)) = self.conn.take() {
                a.disconnect(b.as_ptr());
                b.disconnect(a.as_ptr());
            }
            if let Some(c) = self.controller.take() {
                if self.separate_controller {
                    if let Some(base) = c.cast::<IPluginBase>() {
                        base.terminate();
                    }
                }
            }
            if let Some(base) = self.component.cast::<IPluginBase>() {
                base.terminate();
            }
        }
        let _ = (&self.handler, &self.host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vst::{module::is_instrument, scan};

    /// Plugins keep process-global state; load them one test at a time.
    static PLUGIN_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn find(name: &str) -> Option<(std::path::PathBuf, String)> {
        let mut mods = Vec::new();
        for d in scan::default_dirs() {
            scan::find_modules(&d, 3, &mut mods);
        }
        let m = mods.into_iter().find(|m| m.to_string_lossy().contains(name))?;
        let cls = Module::load(&m).ok()?.classes(&m).into_iter().find(is_instrument)?;
        Some((m, cls.cid))
    }

    fn peak_after_note(inst: &mut Instrument, blocks: usize, note: bool) -> f32 {
        let (mut l, mut r) = (vec![0.0f32; 256], vec![0.0f32; 256]);
        let mut peak = 0.0f32;
        for b in 0..blocks {
            let msgs: &[MidiMsg] = if b == 0 && note { &[MidiMsg::NoteOn { ch: 0, note: 60, vel: 100 }] } else { &[] };
            inst.process(msgs, &mut l, &mut r);
            peak = l.iter().chain(r.iter()).fold(peak, |p, s| p.max(s.abs()));
        }
        peak
    }

    #[test]
    fn all_notes_off_silences_the_instrument() {
        let _guard = PLUGIN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let Some((path, cid)) = find("Nekobi") else {
            eprintln!("skipped: Nekobi not installed");
            return;
        };
        let run = |release: bool| {
            let mut inst = Instrument::load(&path, &cid, 48000.0, 512, None).unwrap();
            assert!(inst.mapped_controllers() > 0, "plugin should expose MIDI CC mapping");
            let (mut l, mut r) = (vec![0.0f32; 256], vec![0.0f32; 256]);
            inst.process(&[MidiMsg::NoteOn { ch: 0, note: 48, vel: 100 }], &mut l, &mut r);
            for _ in 0..40 {
                inst.process(&[], &mut l, &mut r);
            }
            let sounding = l.iter().fold(0.0f32, |p, s| p.max(s.abs()));
            assert!(sounding > 0.005, "note holds (peak {sounding})");
            if release {
                inst.process(&[MidiMsg::Cc { ch: 0, cc: 123, value: 0 }], &mut l, &mut r);
            }
            let mut tail = 0.0f32;
            for _ in 0..400 {
                inst.process(&[], &mut l, &mut r);
                tail = l.iter().fold(0.0f32, |p, s| p.max(s.abs()));
            }
            tail
        };
        let held = run(false);
        let released = run(true);
        assert!(held > 0.005, "without all-notes-off the note keeps sounding ({held})");
        assert!(released < 0.001, "CC123 must silence it ({released})");
    }

    /// Edit a parameter the way the plugin GUI does, save, reload from the saved bytes: value must survive.
    #[test]
    fn state_round_trips_through_save_and_load() {
        let _guard = PLUGIN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let Some((path, cid)) = find("Kars") else {
            eprintln!("skipped: Kars not installed");
            return;
        };
        let mut a = Instrument::load(&path, &cid, 48000.0, 512, None).unwrap();
        let ha = a.handle();
        let ctrl = ha.controller.clone().expect("controller");
        let (id, before) = unsafe {
            let mut found = None;
            for i in 0..ctrl.getParameterCount() {
                let mut info: ParameterInfo = std::mem::zeroed();
                ctrl.getParameterInfo(i, &mut info);
                if info.flags & ParameterInfo_::ParameterFlags_::kCanAutomate as i32 != 0 && info.flags & ParameterInfo_::ParameterFlags_::kIsReadOnly as i32 == 0 && info.stepCount == 0 {
                    found = Some((info.id, ctrl.getParamNormalized(info.id)));
                    break;
                }
            }
            found.expect("an automatable continuous parameter")
        };
        let target = if before > 0.5 { 0.1 } else { 0.9 };
        unsafe { a.handler.performEdit(id, target) };
        let (mut l, mut r) = (vec![0.0f32; 256], vec![0.0f32; 256]);
        a.process(&[], &mut l, &mut r); // applies the edit to the processor
        let state = ha.save_state().expect("state");
        assert!(state.len() > 8);
        drop(ctrl);
        drop(ha);
        drop(a);

        let b = Instrument::load(&path, &cid, 48000.0, 512, Some(&state)).unwrap();
        let hb = b.handle();
        let got = unsafe { hb.controller.as_ref().unwrap().getParamNormalized(id) };
        assert!((got - target).abs() < 0.02, "restored {got}, wanted {target} (was {before})");
        assert!(split_state(&state).is_some());
        assert!(split_state(b"junk").is_none());
    }

    #[test]
    fn real_instruments_make_sound_offline() {
        let _guard = PLUGIN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut tested = 0;
        for name in ["Kars", "Nekobi"] {
            let Some((path, cid)) = find(name) else {
                eprintln!("skipped {name}: not installed");
                continue;
            };
            let mut inst = Instrument::load(&path, &cid, 48000.0, 512, None).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(inst.name, name);
            let silent = peak_after_note(&mut inst, 20, false);
            assert!(silent < 1e-4, "{name}: silent without notes ({silent})");
            let loud = peak_after_note(&mut inst, 100, true);
            assert!(loud > 0.005, "{name}: note-on must produce audio (peak {loud})");
            tested += 1;
        }
        eprintln!("rendered {tested} instruments");
    }
}
