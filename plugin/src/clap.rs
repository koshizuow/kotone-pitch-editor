//! The CLAP side: the entry, the factory, the plug-in with its audio ports (one stereo in, one stereo out, in place),
//! one parameter (Capture: while on, the track is recorded as the host plays), and its state in the host's project.
//! Turning Capture off makes what was recorded the take: from then on it plays in its place (the render, once there
//! are edits). In a DAW with ARA (ara.rs) the plug-in reads the track's audio itself: bound as playback renderer, it
//! plays the regions the DAW assigns it in place of the track, and Capture is not needed.
use crate::ara::{Plan, Renderer};
use crate::engine::{Capture, Engine, Playback, Shared};
use crate::state::Saved;
use clap_sys::events::*;
use clap_sys::ext::audio_ports::*;
use clap_sys::ext::configurable_audio_ports::*;
use clap_sys::ext::gui::CLAP_EXT_GUI;
use clap_sys::ext::params::*;
use clap_sys::ext::state::*;
use clap_sys::factory::plugin_factory::*;
use clap_sys::fixedpoint::CLAP_SECTIME_FACTOR;
use clap_sys::host::clap_host;
use clap_sys::id::clap_id;
use clap_sys::plugin::*;
use clap_sys::process::*;
use clap_sys::stream::*;
use clap_sys::version::CLAP_VERSION;
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// the longest take: ten minutes of song from its start
const MAX_SECONDS: f64 = 600.0;
const CAPTURE: clap_id = 0;

struct Ptrs([*const c_char; 5]);
unsafe impl Sync for Ptrs {}
static FEATURES: Ptrs = Ptrs([c"audio-effect".as_ptr(), c"stereo".as_ptr(), c"mono".as_ptr(), c"ara:supported".as_ptr(), std::ptr::null()]);

struct Desc(clap_plugin_descriptor);
unsafe impl Sync for Desc {}
static DESC: Desc = Desc(clap_plugin_descriptor {
    clap_version: CLAP_VERSION,
    id: c"kotone.pitch-editor".as_ptr(),
    name: c"Kotone".as_ptr(),
    vendor: c"Kotone".as_ptr(),
    url: c"https://github.com/koshizuow/kotone-pitch-editor".as_ptr(),
    manual_url: c"https://github.com/koshizuow/kotone-pitch-editor/blob/main/docs/guide.md".as_ptr(),
    support_url: c"https://github.com/koshizuow/kotone-pitch-editor/issues".as_ptr(),
    version: c"0.2.0".as_ptr(),
    description: c"Notes moved by hand: the track captured as the host plays, then edited".as_ptr(),
    features: &FEATURES.0 as *const _ as *const *const c_char,
});

/// the host, usable from any thread (CLAP says which of its functions may be called from where)
#[derive(Clone, Copy)]
pub struct HostPtr(pub *const clap_host);
unsafe impl Send for HostPtr {}
unsafe impl Sync for HostPtr {}

impl HostPtr {
    /// asks for on_main_thread (thread-safe in CLAP)
    pub fn request_callback(&self) {
        unsafe {
            if let Some(f) = (*self.0).request_callback {
                f(self.0);
            }
        }
    }

    unsafe fn ext<T>(&self, id: &CStr) -> Option<&T> {
        let f = (*self.0).get_extension?;
        (f(self.0, id.as_ptr()) as *const T).as_ref()
    }
}

/// What the instance's threads share: the audio thread's half, the document, the work for the main thread
pub struct Inner {
    pub shared: Arc<Shared>,
    pub host: HostPtr,
    /// the document: the take and the editor's project
    pub doc: Mutex<Saved>,
    /// bumped when the take is replaced (a new capture, a loaded state): an open editor starts again on it
    pub take_gen: AtomicU64,
    rate: AtomicU64,
    /// what plays now, and every buffer handed to the audio thread until it has let go of it (so that it is never
    /// the last owner: nothing is freed on the audio thread)
    current: Mutex<Option<Arc<Playback>>>,
    kept: Mutex<Vec<Arc<Playback>>>,
    /// main-thread work asked for from other threads
    want_buffer: AtomicBool,
    want_take: AtomicBool,
    want_dirty: AtomicBool,
    want_rescan: AtomicBool,
    /// the folder with the pitch model
    pub models: String,
    /// the ARA playback renderer (idle unless the DAW binds the instance to its ARA document)
    pub renderer: Arc<Renderer>,
    /// the channels of the main ports (1 or 2; the DAW may ask for mono)
    channels: AtomicU32,
}

/// One instance
pub struct Plugin {
    clap: clap_plugin,
    pub inner: Arc<Inner>,
    /// the audio thread's (between activate and deactivate), and its room for in-place input
    engine: Option<Engine>,
    scratch: Vec<Vec<f32>>,
    gui: Option<crate::gui::Gui>,
    /// the ARA binding (answers the ARA plug-in extension) and the audio thread's plan of regions
    ara: Option<ara2_bridge_companion::clap::ClapAraPluginAdapter>,
    plan: Option<Arc<Plan>>,
}

unsafe fn this<'a>(p: *const clap_plugin) -> &'a mut Plugin {
    &mut *((*p).plugin_data as *mut Plugin)
}

impl Inner {
    pub fn rate(&self) -> f64 {
        f64::from_bits(self.rate.load(Ordering::Relaxed))
    }

    fn request_callback(&self) {
        self.host.request_callback();
    }

    /// a Capture change, from the audio thread, a flush or the editor
    pub fn set_capture(&self, on: bool) {
        let was = self.shared.armed.swap(on, Ordering::Relaxed);
        crate::gui::log(&format!("capture {was} -> {on}"));
        if on && !was {
            self.want_buffer.store(true, Ordering::Relaxed);
            self.request_callback();
        } else if !on && was {
            self.want_take.store(true, Ordering::Relaxed);
            self.request_callback();
        }
    }

    /// the Capture button in the editor: as from the host, and the host told the parameter's new value
    pub fn capture_from_editor(&self, on: bool) {
        self.set_capture(on);
        self.want_rescan.store(true, Ordering::Relaxed);
        self.request_callback();
    }

    /// the host told its project changed (ARA edits: kept in the ARA archive, which the host saves with it)
    pub fn mark_dirty(&self) {
        self.want_dirty.store(true, Ordering::Relaxed);
        self.request_callback();
    }

    /// the editor's edits: kept in the document, the host told its project changed
    pub fn edited(&self, project: &str, f0: &[f64]) {
        let mut d = self.doc.lock().unwrap();
        d.project = project.to_string();
        if d.f0.len() != f0.len() {
            d.f0 = f0.to_vec();
        }
        self.want_dirty.store(true, Ordering::Relaxed);
        self.request_callback();
    }

    fn events(&self, list: *const clap_input_events) {
        if list.is_null() {
            return;
        }
        unsafe {
            let (Some(size), Some(get)) = ((*list).size, (*list).get) else { return };
            for i in 0..size(list) {
                let h = get(list, i);
                if !h.is_null() && (*h).space_id == CLAP_CORE_EVENT_SPACE_ID && (*h).type_ == CLAP_EVENT_PARAM_VALUE {
                    let e = &*(h as *const clap_event_param_value);
                    if e.param_id == CAPTURE {
                        self.set_capture(e.value >= 0.5);
                    }
                }
            }
        }
    }

    /// a buffer to capture into, ready before Capture is turned on (an offline render keeps the main thread busy
    /// until it ends: asking for one then would come too late). Ten minutes; the pages are only taken as written.
    fn ready_buffer(&self) {
        let mut c = self.shared.capture.lock().unwrap();
        if c.is_none() && self.rate() > 0.0 {
            *c = Some(Capture { buf: vec![0.0; (MAX_SECONDS * self.rate()) as usize], lo: 0, hi: 0 });
        }
    }

    /// on the main thread: what was captured made the take (and a fresh buffer readied); the host told of changes
    pub fn main_thread_work(&self) {
        if self.want_buffer.swap(false, Ordering::Relaxed) {
            self.ready_buffer();
        }
        if self.want_take.swap(false, Ordering::Relaxed) {
            let c = self.shared.capture.lock().unwrap().take();
            crate::gui::log(&format!("take from capture: {:?}", c.as_ref().map(|c| (c.lo, c.hi))));
            if let Some(c) = c.filter(|c| c.hi > c.lo) {
                let take = c.buf[c.lo..c.hi].to_vec();
                *self.doc.lock().unwrap() = Saved { rate: self.rate() as u32, at: c.lo as u64, take: take.clone(), f0: Vec::new(), project: String::new() };
                self.take_gen.fetch_add(1, Ordering::Relaxed);
                self.play(c.lo, Arc::new(take));
                self.want_dirty.store(true, Ordering::Relaxed);
            }
            self.ready_buffer();
        }
        unsafe {
            if self.want_dirty.swap(false, Ordering::Relaxed) {
                if let Some(f) = self.host.ext::<clap_host_state>(CLAP_EXT_STATE).and_then(|s| s.mark_dirty) {
                    f(self.host.0);
                }
            }
            if self.want_rescan.swap(false, Ordering::Relaxed) {
                if let Some(f) = self.host.ext::<clap_host_params>(CLAP_EXT_PARAMS).and_then(|s| s.rescan) {
                    f(self.host.0, CLAP_PARAM_RESCAN_VALUES);
                }
            }
        }
        self.release();
    }

    /// what plays over the take's stretch from now on
    pub fn play(&self, at: usize, samples: Arc<Vec<f32>>) {
        let p = Arc::new(Playback { at, samples });
        self.kept.lock().unwrap().push(p.clone());
        *self.current.lock().unwrap() = Some(p.clone());
        *self.shared.playback.lock().unwrap() = Some(p);
        self.release();
    }

    /// the buffers the audio thread has let go of, freed here (the current one stays)
    fn release(&self) {
        let cur = self.current.lock().unwrap().clone();
        self.kept.lock().unwrap().retain(|k| Arc::strong_count(k) > 1 || cur.as_ref().is_some_and(|c| Arc::ptr_eq(c, k)));
    }

    /// the saved project rendered on its own thread (no window needed), then played
    /// the saved project rendered and played, before the load returns: a host may render offline right after
    /// loading (SoundCraft makes a new instance from the state for each bounce): rendered on another thread, the
    /// first bounce played the take unedited (found 2026-12-01). The editor renders only what changed later on; here
    /// it is the whole take once (milliseconds for a phrase, a second or two for a whole song edited throughout).
    fn render_saved(&self) {
        let (take, rate, f0, project, at) = {
            let d = self.doc.lock().unwrap();
            (d.take.clone(), d.rate, d.f0.clone(), d.project.clone(), d.at as usize)
        };
        if project.is_empty() || f0.is_empty() {
            return;
        }
        if let Some(out) = kotone::render_project(&take, rate, &f0, &project) {
            self.play(at, Arc::new(out));
        }
    }
}

// ---- the plug-in's functions

unsafe extern "C" fn init(p: *const clap_plugin) -> bool {
    let s = this(p);
    s.ara = crate::ara::attach(p, &s.inner.renderer);
    true
}

unsafe extern "C" fn destroy(p: *const clap_plugin) {
    drop(Box::from_raw((*p).plugin_data as *mut Plugin));
}

unsafe extern "C" fn activate(p: *const clap_plugin, rate: f64, _min: u32, max: u32) -> bool {
    let s = this(p);
    crate::gui::log(&format!("activate {rate} {max}"));
    s.inner.rate.store(rate.to_bits(), Ordering::Relaxed);
    s.scratch = vec![vec![0.0; max as usize]; 2];
    s.engine = Some(Engine::new(s.inner.shared.clone()));
    s.inner.ready_buffer();
    s.inner.renderer.set_rate(rate);
    if let Some(a) = &s.ara {
        let _ = a.observe_activation();
    }
    // what played before (a take captured at another rate is not played: its samples would be off in time)
    let (cur, take_rate) = (s.inner.current.lock().unwrap().clone(), s.inner.doc.lock().unwrap().rate);
    if let (Some(c), true) = (cur, take_rate as f64 == rate) {
        *s.inner.shared.playback.lock().unwrap() = Some(c);
    }
    true
}

unsafe extern "C" fn deactivate(p: *const clap_plugin) {
    let s = this(p);
    s.engine = None;
    s.plan = None;
    if let Some(a) = &s.ara {
        let _ = a.observe_deactivation();
    }
}

unsafe extern "C" fn start_processing(_: *const clap_plugin) -> bool {
    crate::gui::log("start_processing");
    true
}

unsafe extern "C" fn stop_processing(_: *const clap_plugin) {}

unsafe extern "C" fn reset(_: *const clap_plugin) {}

unsafe extern "C" fn process(p: *const clap_plugin, pr: *const clap_process) -> clap_process_status {
    // denormals flushed to zero while processing (they make every operation on them slow), the host's mode restored
    let _ftz = Ftz::on();
    process_block(p, pr)
}

/// flush-to-zero and denormals-are-zero for the scope (x86; elsewhere nothing)
struct Ftz(#[allow(dead_code)] u32);

impl Ftz {
    #[allow(deprecated)]
    fn on() -> Ftz {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            use std::arch::x86_64::{_mm_getcsr, _mm_setcsr};
            let old = _mm_getcsr();
            _mm_setcsr(old | 0x8040);
            return Ftz(old);
        }
        #[allow(unreachable_code)]
        Ftz(0)
    }
}

impl Drop for Ftz {
    #[allow(deprecated)]
    fn drop(&mut self) {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            std::arch::x86_64::_mm_setcsr(self.0);
        }
    }
}

unsafe fn process_block(p: *const clap_plugin, pr: *const clap_process) -> clap_process_status {
    let s = this(p);
    let pr = &*pr;
    s.inner.events(pr.in_events);
    let n = pr.frames_count as usize;
    let at = if pr.transport.is_null() {
        None
    } else {
        let t = &*pr.transport;
        let ok = t.flags & CLAP_TRANSPORT_IS_PLAYING != 0 && t.flags & CLAP_TRANSPORT_HAS_SECONDS_TIMELINE != 0;
        ok.then(|| ((t.song_pos_seconds as f64 / CLAP_SECTIME_FACTOR as f64) * s.inner.rate()).round().max(0.0) as usize)
    };
    if pr.audio_outputs_count == 0 || pr.audio_outputs.is_null() || n == 0 {
        return CLAP_PROCESS_CONTINUE;
    }
    let out = &*pr.audio_outputs;
    let chans = (out.channel_count as usize).min(2);
    if out.data32.is_null() || chans == 0 || n > s.scratch[0].len() {
        return CLAP_PROCESS_ERROR;
    }
    if s.inner.renderer.playing_regions.load(Ordering::Relaxed) {
        // ARA: the regions in place of the track (the input is not used), silence while the DAW is stopped
        s.inner.shared.playing.store(at.is_some(), Ordering::Relaxed);
        if let Some(a) = at {
            s.inner.shared.position.store(a as i64, Ordering::Relaxed);
        }
        if let Some(new) = s.inner.renderer.take_plan() {
            s.plan = Some(new);
        }
        let mut o0 = std::slice::from_raw_parts_mut(*out.data32, n);
        let mut o1 = if chans == 2 { Some(std::slice::from_raw_parts_mut(*out.data32.add(1), n)) } else { None };
        let mut outs: [&mut [f32]; 2] = [&mut o0, o1.as_deref_mut().unwrap_or(&mut [])];
        let outs = &mut outs[..chans];
        match (&s.plan, at) {
            (Some(plan), Some(a)) => plan.render(outs, a as i64),
            _ => outs.iter_mut().for_each(|o| o.fill(0.0)),
        }
        return CLAP_PROCESS_CONTINUE;
    }
    // the input copied aside first (the host may hand the same buffers in and out)
    let inp = (pr.audio_inputs_count > 0 && !pr.audio_inputs.is_null()).then(|| &*pr.audio_inputs);
    let in_chans = inp.map_or(0, |b| (b.channel_count as usize).min(2));
    for k in 0..in_chans {
        let src = *inp.unwrap().data32.add(k);
        if !src.is_null() {
            std::ptr::copy_nonoverlapping(src, s.scratch[k].as_mut_ptr(), n);
        }
    }
    // (no allocation on this thread: the slices live on the stack)
    let a = &s.scratch[0][..n];
    let b = &s.scratch[in_chans.max(1).min(2) - 1][..n];
    let mut o0 = std::slice::from_raw_parts_mut(*out.data32, n);
    let ins2: [&[f32]; 2] = [a, b];
    let ins_used: &[&[f32]] = if in_chans >= 2 { &ins2 } else if in_chans == 1 { &ins2[..1] } else { &[] };
    if chans == 2 {
        let mut o1 = std::slice::from_raw_parts_mut(*out.data32.add(1), n);
        s.engine.as_mut().unwrap().process(ins_used, &mut [&mut o0, &mut o1], at);
    } else {
        s.engine.as_mut().unwrap().process(ins_used, &mut [&mut o0], at);
    }
    CLAP_PROCESS_CONTINUE
}

unsafe extern "C" fn get_extension(p: *const clap_plugin, id: *const c_char) -> *const c_void {
    let raw = id;
    let id = CStr::from_ptr(id);
    if id.to_bytes().starts_with(b"org.ara-audio.") {
        crate::ara::plugin_extension(p, raw)
    } else if id == CLAP_EXT_CONFIGURABLE_AUDIO_PORTS || id == CLAP_EXT_CONFIGURABLE_AUDIO_PORTS_COMPAT {
        &CONFIGURABLE_PORTS as *const _ as *const c_void
    } else if id == CLAP_EXT_AUDIO_PORTS {
        &AUDIO_PORTS as *const _ as *const c_void
    } else if id == CLAP_EXT_PARAMS {
        &PARAMS as *const _ as *const c_void
    } else if id == CLAP_EXT_STATE {
        &STATE as *const _ as *const c_void
    } else if id == CLAP_EXT_GUI {
        &crate::gui::GUI as *const _ as *const c_void
    } else {
        std::ptr::null()
    }
}

unsafe extern "C" fn on_main_thread(p: *const clap_plugin) {
    crate::gui::log("on_main_thread");
    let s = this(p);
    s.inner.main_thread_work();
    if let Some(g) = &s.gui {
        g.main_thread_callback();
    }
}

/// the instance's editor window (for gui.rs)
pub(crate) unsafe fn gui_of<'a>(p: *const clap_plugin) -> (&'a mut Option<crate::gui::Gui>, Arc<Inner>) {
    let s = this(p);
    (&mut s.gui, s.inner.clone())
}

// ---- audio ports

unsafe extern "C" fn ports_count(_: *const clap_plugin, _is_input: bool) -> u32 {
    1
}

unsafe extern "C" fn ports_get(p: *const clap_plugin, index: u32, is_input: bool, info: *mut clap_audio_port_info) -> bool {
    if index != 0 {
        return false;
    }
    let i = &mut *info;
    i.id = 0;
    write_name(&mut i.name, if is_input { "Input" } else { "Output" });
    i.flags = CLAP_AUDIO_PORT_IS_MAIN;
    let n = this(p).inner.channels.load(Ordering::Relaxed);
    i.channel_count = n;
    i.port_type = if n == 1 { CLAP_PORT_MONO.as_ptr() } else { CLAP_PORT_STEREO.as_ptr() };
    i.in_place_pair = 0;
    true
}

static AUDIO_PORTS: clap_plugin_audio_ports = clap_plugin_audio_ports { count: Some(ports_count), get: Some(ports_get) };

/// mono or stereo, the same in and out (the official ARA test host asks for mono for a mono file)
unsafe extern "C" fn can_configure(_: *const clap_plugin, req: *const clap_audio_port_configuration_request, n: u32) -> bool {
    if req.is_null() || n == 0 {
        return false;
    }
    let r = std::slice::from_raw_parts(req, n as usize);
    let c = r[0].channel_count;
    (c == 1 || c == 2) && r.iter().all(|x| x.port_index == 0 && x.channel_count == c)
}

unsafe extern "C" fn configure(p: *const clap_plugin, req: *const clap_audio_port_configuration_request, n: u32) -> bool {
    if !can_configure(p, req, n) {
        return false;
    }
    this(p).inner.channels.store((*req).channel_count, Ordering::Relaxed);
    true
}

static CONFIGURABLE_PORTS: clap_plugin_configurable_audio_ports =
    clap_plugin_configurable_audio_ports { can_apply_configuration: Some(can_configure), apply_configuration: Some(configure) };

fn write_name(dst: &mut [c_char], s: &str) {
    let b = s.as_bytes();
    let n = b.len().min(dst.len() - 1);
    for (d, c) in dst.iter_mut().zip(&b[..n]) {
        *d = *c as c_char;
    }
    dst[n] = 0;
}

// ---- the parameter

unsafe extern "C" fn params_count(_: *const clap_plugin) -> u32 {
    1
}

unsafe extern "C" fn params_info(_: *const clap_plugin, index: u32, info: *mut clap_param_info) -> bool {
    if index != 0 {
        return false;
    }
    let i = &mut *info;
    i.id = CAPTURE;
    i.flags = CLAP_PARAM_IS_STEPPED;
    i.cookie = std::ptr::null_mut();
    write_name(&mut i.name, "Capture");
    write_name(&mut i.module, "");
    (i.min_value, i.max_value, i.default_value) = (0.0, 1.0, 0.0);
    true
}

unsafe extern "C" fn params_value(p: *const clap_plugin, id: clap_id, value: *mut f64) -> bool {
    if id != CAPTURE {
        return false;
    }
    *value = if this(p).inner.shared.armed.load(Ordering::Relaxed) { 1.0 } else { 0.0 };
    true
}

unsafe extern "C" fn params_to_text(_: *const clap_plugin, id: clap_id, value: f64, out: *mut c_char, size: u32) -> bool {
    if id != CAPTURE || size == 0 {
        return false;
    }
    let dst = std::slice::from_raw_parts_mut(out, size as usize);
    write_name(dst, if value >= 0.5 { "On" } else { "Off" });
    true
}

unsafe extern "C" fn params_from_text(_: *const clap_plugin, id: clap_id, text: *const c_char, value: *mut f64) -> bool {
    if id != CAPTURE {
        return false;
    }
    match CStr::from_ptr(text).to_str() {
        Ok("On") | Ok("1") => *value = 1.0,
        Ok("Off") | Ok("0") => *value = 0.0,
        _ => return false,
    }
    true
}

unsafe extern "C" fn params_flush(p: *const clap_plugin, ins: *const clap_input_events, _out: *const clap_output_events) {
    crate::gui::log("params flush");
    this(p).inner.events(ins);
}

static PARAMS: clap_plugin_params = clap_plugin_params {
    count: Some(params_count),
    get_info: Some(params_info),
    get_value: Some(params_value),
    value_to_text: Some(params_to_text),
    text_to_value: Some(params_from_text),
    flush: Some(params_flush),
};

// ---- the state

unsafe extern "C" fn state_save(p: *const clap_plugin, stream: *const clap_ostream) -> bool {
    let bytes = this(p).inner.doc.lock().unwrap().to_bytes();
    crate::gui::log(&format!("state save {} bytes", bytes.len()));
    let Some(write) = (*stream).write else { return false };
    let mut at = 0;
    while at < bytes.len() {
        let n = write(stream, bytes[at..].as_ptr() as *const c_void, (bytes.len() - at) as u64);
        if n <= 0 {
            return false;
        }
        at += n as usize;
    }
    true
}

unsafe extern "C" fn state_load(p: *const clap_plugin, stream: *const clap_istream) -> bool {
    let Some(read) = (*stream).read else { return false };
    let mut bytes = Vec::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = read(stream, buf.as_mut_ptr() as *mut c_void, buf.len() as u64);
        if n < 0 {
            return false;
        }
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buf[..n as usize]);
    }
    let Some(saved) = Saved::from_bytes(&bytes) else { return false };
    let inner = &this(p).inner;
    let take = (!saved.take.is_empty()).then(|| (saved.at as usize, Arc::new(saved.take.clone())));
    *inner.doc.lock().unwrap() = saved;
    inner.take_gen.fetch_add(1, Ordering::Relaxed);
    // the take plays at once; the render with the edits takes its place when ready
    if let Some((at, x)) = take {
        inner.play(at, x);
        inner.render_saved();
    }
    true
}

static STATE: clap_plugin_state = clap_plugin_state { save: Some(state_save), load: Some(state_load) };

// ---- the factory and the entry

unsafe extern "C" fn factory_count(_: *const clap_plugin_factory) -> u32 {
    1
}

unsafe extern "C" fn factory_desc(_: *const clap_plugin_factory, index: u32) -> *const clap_plugin_descriptor {
    if index == 0 {
        &DESC.0
    } else {
        std::ptr::null()
    }
}

unsafe extern "C" fn factory_create(_: *const clap_plugin_factory, host: *const clap_host, id: *const c_char) -> *const clap_plugin {
    if host.is_null() || id.is_null() || CStr::from_ptr(id) != CStr::from_ptr(DESC.0.id) {
        return std::ptr::null();
    }
    let p = Box::into_raw(Box::new(Plugin {
        clap: clap_plugin {
            desc: &DESC.0,
            plugin_data: std::ptr::null_mut(),
            init: Some(init),
            destroy: Some(destroy),
            activate: Some(activate),
            deactivate: Some(deactivate),
            start_processing: Some(start_processing),
            stop_processing: Some(stop_processing),
            reset: Some(reset),
            process: Some(process),
            get_extension: Some(get_extension),
            on_main_thread: Some(on_main_thread),
        },
        inner: Arc::new(Inner {
            shared: Arc::new(Shared::default()),
            host: HostPtr(host),
            doc: Mutex::new(Saved::default()),
            take_gen: AtomicU64::new(0),
            rate: AtomicU64::new(0f64.to_bits()),
            current: Mutex::new(None),
            kept: Mutex::new(Vec::new()),
            want_buffer: AtomicBool::new(false),
            want_take: AtomicBool::new(false),
            want_dirty: AtomicBool::new(false),
            want_rescan: AtomicBool::new(false),
            models: models_dir(),
            renderer: Renderer::new(),
            channels: AtomicU32::new(2),
        }),
        engine: None,
        scratch: Vec::new(),
        gui: None,
        ara: None,
        plan: None,
    }));
    (*p).clap.plugin_data = p as *mut c_void;
    &(*p).clap
}

static FACTORY: clap_plugin_factory = clap_plugin_factory {
    get_plugin_count: Some(factory_count),
    get_plugin_descriptor: Some(factory_desc),
    create_plugin: Some(factory_create),
};

/// where the plug-in file is (given to the entry by the host)
static PLUGIN_PATH: Mutex<String> = Mutex::new(String::new());

/// the pitch model's folder: PE_MODELS; else the first with the model of: `kotone-models` beside the plug-in
/// file, beside the .vst3 bundle the file is in, and the user's data folder (~/.local/share/kotone/models,
/// %LOCALAPPDATA%\kotone\models; also when none has it)
fn models_dir() -> String {
    if let Ok(m) = std::env::var("PE_MODELS") {
        return m;
    }
    let file = std::path::PathBuf::from(PLUGIN_PATH.lock().unwrap().clone());
    let mut tries = beside_plugin(&file);
    let env = |k: &str| std::env::var_os(k).map(std::path::PathBuf::from);
    let data = if cfg!(windows) { env("LOCALAPPDATA") } else { env("XDG_DATA_HOME").or_else(|| env("HOME").map(|h| h.join(".local/share"))) };
    if let Some(d) = data {
        tries.push(d.join("kotone").join("models"));
    }
    // none has it: the user's data folder, where the install notes put it (named in the error the editor shows)
    tries.iter().find(|d| d.join("rmvpe.ncnn.param").exists()).or(tries.last()).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default()
}

/// `kotone-models` beside the plug-in file, then beside the .vst3 bundle it is in (the outermost `.vst3`: on Windows
/// the binary inside the bundle is named `.vst3` too)
fn beside_plugin(file: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut tries = Vec::new();
    if let Some(d) = file.parent() {
        tries.push(d.join("kotone-models"));
    }
    if let Some(bundle) = file.ancestors().filter(|a| a.extension().is_some_and(|e| e.eq_ignore_ascii_case("vst3"))).last() {
        if let Some(d) = bundle.parent() {
            tries.push(d.join("kotone-models"));
        }
    }
    tries
}

#[cfg(test)]
mod model_dir_tests {
    use std::path::PathBuf;

    /// the bundle's folder, not the binary's, also where the binary is named `.vst3` (Windows)
    #[test]
    fn the_models_are_looked_for_beside_the_bundle() {
        let p = |s: &str| PathBuf::from(s);
        for (file, contents) in [
            ("/v/Kotone.vst3/Contents/x86_64-win/Kotone.vst3", "/v/Kotone.vst3/Contents/x86_64-win"),
            ("/v/Kotone.vst3/Contents/x86_64-linux/Kotone.so", "/v/Kotone.vst3/Contents/x86_64-linux"),
        ] {
            assert_eq!(super::beside_plugin(&p(file)), vec![p(contents).join("kotone-models"), p("/v/kotone-models")]);
        }
        assert_eq!(super::beside_plugin(&p("/c/kotone.clap")), vec![p("/c/kotone-models")]);
    }
}

unsafe extern "C" fn entry_init(path: *const c_char) -> bool {
    if !path.is_null() {
        *PLUGIN_PATH.lock().unwrap() = CStr::from_ptr(path).to_string_lossy().into_owned();
    }
    #[cfg(windows)]
    preload_openmp();
    true
}

/// Windows: the OpenMP runtime the pitch model runs on (vcomp140.dll, delay-loaded: the release build links with
/// /DELAYLOAD:VCOMP140.DLL) loaded from beside the plug-in file, where the package puts it, so that no Visual C++
/// Redistributable is needed. A DAW loads a plug-in's own imports from its own folders, not the plug-in's; loaded
/// here by its full path, the delay-load finds it by name. Without the file there the system's copy is used.
#[cfg(windows)]
fn preload_openmp() {
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
    }
    let file = std::path::PathBuf::from(PLUGIN_PATH.lock().unwrap().clone());
    let Some(dll) = file.parent().map(|d| d.join("vcomp140.dll")).filter(|d| d.exists()) else { return };
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = dll.as_os_str().encode_wide().chain([0]).collect();
    // Safety: a NUL-terminated wide path; the module stays loaded for the process
    let h = unsafe { LoadLibraryW(wide.as_ptr()) };
    crate::gui::log(&format!("openmp: {} {}", dll.display(), if h.is_null() { "not loaded" } else { "loaded" }));
}

unsafe extern "C" fn entry_deinit() {}

unsafe extern "C" fn entry_factory(id: *const c_char) -> *const c_void {
    if id.is_null() {
        return std::ptr::null();
    }
    let id = CStr::from_ptr(id);
    if id == CLAP_PLUGIN_FACTORY_ID {
        &FACTORY as *const _ as *const c_void
    } else {
        crate::ara::entry_factory(id.to_str().unwrap_or(""))
    }
}

#[allow(non_upper_case_globals)]
#[no_mangle]
pub static clap_entry: clap_sys::entry::clap_plugin_entry = clap_sys::entry::clap_plugin_entry {
    clap_version: CLAP_VERSION,
    init: Some(entry_init),
    deinit: Some(entry_deinit),
    get_factory: Some(entry_factory),
};
