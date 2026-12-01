//! The CLAP side: the entry, the factory, the plug-in with its audio ports (one stereo in, one stereo out, in place),
//! one parameter (Capture: while on, the track is recorded as the host plays), and its state in the host's project.
//! Turning Capture off makes what was recorded the take: from then on it plays in its place (the render, once there
//! are edits).
use crate::engine::{Capture, Engine, Playback, Shared};
use crate::state::Saved;
use clap_sys::events::*;
use clap_sys::ext::audio_ports::*;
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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// the longest take: ten minutes of song from its start
const MAX_SECONDS: f64 = 600.0;
const CAPTURE: clap_id = 0;

struct Ptrs([*const c_char; 3]);
unsafe impl Sync for Ptrs {}
static FEATURES: Ptrs = Ptrs([c"audio-effect".as_ptr(), c"stereo".as_ptr(), std::ptr::null()]);

struct Desc(clap_plugin_descriptor);
unsafe impl Sync for Desc {}
static DESC: Desc = Desc(clap_plugin_descriptor {
    clap_version: CLAP_VERSION,
    id: c"pitch-editor.capture".as_ptr(),
    name: c"Pitch Editor".as_ptr(),
    vendor: c"pitch-editor".as_ptr(),
    url: c"".as_ptr(),
    manual_url: c"".as_ptr(),
    support_url: c"".as_ptr(),
    version: c"0.1.0".as_ptr(),
    description: c"Notes moved by hand: the track captured as the host plays, then edited".as_ptr(),
    features: &FEATURES.0 as *const _ as *const *const c_char,
});

/// One instance
pub struct Plugin {
    clap: clap_plugin,
    host: *const clap_host,
    pub shared: Arc<Shared>,
    rate: f64,
    /// the audio thread's (between activate and deactivate), and its room for in-place input
    engine: Option<Engine>,
    scratch: Vec<Vec<f32>>,
    /// main-thread work asked for by the audio thread
    want_buffer: AtomicBool,
    want_take: AtomicBool,
    /// the document: the take and the editor's project
    pub doc: Mutex<Saved>,
}

unsafe impl Send for Plugin {}
unsafe impl Sync for Plugin {}

unsafe fn this<'a>(p: *const clap_plugin) -> &'a mut Plugin {
    &mut *((*p).plugin_data as *mut Plugin)
}

impl Plugin {
    fn request_callback(&self) {
        unsafe {
            if let Some(f) = (*self.host).request_callback {
                f(self.host);
            }
        }
    }

    /// a Capture change, from the audio thread or a flush
    fn set_capture(&self, on: bool) {
        let was = self.shared.armed.swap(on, Ordering::Relaxed);
        if on && !was {
            self.want_buffer.store(true, Ordering::Relaxed);
            self.request_callback();
        } else if !on && was {
            self.want_take.store(true, Ordering::Relaxed);
            self.request_callback();
        }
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

    /// on the main thread: a buffer to capture into, or what was captured made the take
    pub fn main_thread_work(&self) {
        if self.want_buffer.swap(false, Ordering::Relaxed) && self.rate > 0.0 {
            let n = (MAX_SECONDS * self.rate) as usize;
            *self.shared.capture.lock().unwrap() = Some(Capture { buf: vec![0.0; n], lo: 0, hi: 0 });
        }
        if self.want_take.swap(false, Ordering::Relaxed) {
            let c = self.shared.capture.lock().unwrap().take();
            if let Some(c) = c.filter(|c| c.hi > c.lo) {
                let take = c.buf[c.lo..c.hi].to_vec();
                let mut d = self.doc.lock().unwrap();
                *d = Saved { rate: self.rate as u32, at: c.lo as u64, take: take.clone(), f0: Vec::new(), project: String::new() };
                self.play(c.lo, Arc::new(take));
            }
        }
    }

    /// what plays over the take's stretch from now on
    pub fn play(&self, at: usize, samples: Arc<Vec<f32>>) {
        *self.shared.playback.lock().unwrap() = Some(Arc::new(Playback { at, samples }));
    }
}

// ---- the plug-in's functions

unsafe extern "C" fn init(_: *const clap_plugin) -> bool {
    true
}

unsafe extern "C" fn destroy(p: *const clap_plugin) {
    drop(Box::from_raw((*p).plugin_data as *mut Plugin));
}

unsafe extern "C" fn activate(p: *const clap_plugin, rate: f64, _min: u32, max: u32) -> bool {
    let s = this(p);
    s.rate = rate;
    s.scratch = vec![vec![0.0; max as usize]; 2];
    s.engine = Some(Engine::new(s.shared.clone()));
    // a take captured at another rate is not played (its samples would be off in time)
    let d = s.doc.lock().unwrap();
    if !d.take.is_empty() && d.rate as f64 == rate {
        s.play(d.at as usize, Arc::new(d.take.clone()));
    }
    true
}

unsafe extern "C" fn deactivate(p: *const clap_plugin) {
    this(p).engine = None;
}

unsafe extern "C" fn start_processing(_: *const clap_plugin) -> bool {
    true
}

unsafe extern "C" fn stop_processing(_: *const clap_plugin) {}

unsafe extern "C" fn reset(_: *const clap_plugin) {}

unsafe extern "C" fn process(p: *const clap_plugin, pr: *const clap_process) -> clap_process_status {
    let s = this(p);
    let pr = &*pr;
    s.events(pr.in_events);
    let n = pr.frames_count as usize;
    let at = if pr.transport.is_null() {
        None
    } else {
        let t = &*pr.transport;
        let ok = t.flags & CLAP_TRANSPORT_IS_PLAYING != 0 && t.flags & CLAP_TRANSPORT_HAS_SECONDS_TIMELINE != 0;
        ok.then(|| ((t.song_pos_seconds as f64 / CLAP_SECTIME_FACTOR as f64) * s.rate).round().max(0.0) as usize)
    };
    if pr.audio_outputs_count == 0 || pr.audio_outputs.is_null() || n == 0 {
        return CLAP_PROCESS_CONTINUE;
    }
    let out = &*pr.audio_outputs;
    let chans = (out.channel_count as usize).min(2);
    if out.data32.is_null() || chans == 0 || n > s.scratch[0].len() {
        return CLAP_PROCESS_ERROR;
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

unsafe extern "C" fn get_extension(_: *const clap_plugin, id: *const c_char) -> *const c_void {
    let id = CStr::from_ptr(id);
    if id == CLAP_EXT_AUDIO_PORTS {
        &AUDIO_PORTS as *const _ as *const c_void
    } else if id == CLAP_EXT_PARAMS {
        &PARAMS as *const _ as *const c_void
    } else if id == CLAP_EXT_STATE {
        &STATE as *const _ as *const c_void
    } else {
        std::ptr::null()
    }
}

unsafe extern "C" fn on_main_thread(p: *const clap_plugin) {
    this(p).main_thread_work();
}

// ---- audio ports

unsafe extern "C" fn ports_count(_: *const clap_plugin, _is_input: bool) -> u32 {
    1
}

unsafe extern "C" fn ports_get(_: *const clap_plugin, index: u32, is_input: bool, info: *mut clap_audio_port_info) -> bool {
    if index != 0 {
        return false;
    }
    let i = &mut *info;
    i.id = 0;
    write_name(&mut i.name, if is_input { "Input" } else { "Output" });
    i.flags = CLAP_AUDIO_PORT_IS_MAIN;
    i.channel_count = 2;
    i.port_type = CLAP_PORT_STEREO.as_ptr();
    i.in_place_pair = 0;
    true
}

static AUDIO_PORTS: clap_plugin_audio_ports = clap_plugin_audio_ports { count: Some(ports_count), get: Some(ports_get) };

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
    *value = if this(p).shared.armed.load(Ordering::Relaxed) { 1.0 } else { 0.0 };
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
    this(p).events(ins);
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
    let bytes = this(p).doc.lock().unwrap().to_bytes();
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
    let s = this(p);
    if !saved.take.is_empty() && (s.rate == 0.0 || saved.rate as f64 == s.rate) {
        s.play(saved.at as usize, Arc::new(saved.take.clone()));
    }
    *s.doc.lock().unwrap() = saved;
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
        host,
        shared: Arc::new(Shared::default()),
        rate: 0.0,
        engine: None,
        scratch: Vec::new(),
        want_buffer: AtomicBool::new(false),
        want_take: AtomicBool::new(false),
        doc: Mutex::new(Saved::default()),
    }));
    (*p).clap.plugin_data = p as *mut c_void;
    &(*p).clap
}

static FACTORY: clap_plugin_factory = clap_plugin_factory {
    get_plugin_count: Some(factory_count),
    get_plugin_descriptor: Some(factory_desc),
    create_plugin: Some(factory_create),
};

unsafe extern "C" fn entry_init(_path: *const c_char) -> bool {
    true
}

unsafe extern "C" fn entry_deinit() {}

unsafe extern "C" fn entry_factory(id: *const c_char) -> *const c_void {
    if !id.is_null() && CStr::from_ptr(id) == CLAP_PLUGIN_FACTORY_ID {
        &FACTORY as *const _ as *const c_void
    } else {
        std::ptr::null()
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
