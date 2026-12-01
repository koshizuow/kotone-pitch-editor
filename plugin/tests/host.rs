//! A small host, through the plug-in's C entry as a host sees it: the factory, a plug-in made and activated, blocks
//! processed with the transport and a Capture change, the main-thread callback, the state saved and loaded into a
//! second instance.
use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::events::*;
use clap_sys::ext::audio_ports::*;
use clap_sys::ext::params::*;
use clap_sys::ext::state::*;
use clap_sys::factory::plugin_factory::*;
use clap_sys::fixedpoint::CLAP_SECTIME_FACTOR;
use clap_sys::host::clap_host;
use clap_sys::plugin::clap_plugin;
use clap_sys::process::*;
use clap_sys::stream::*;
use clap_sys::version::CLAP_VERSION;
use pitch_editor_plugin::clap::clap_entry;
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicU32, Ordering};

static CALLBACKS: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn host_ext(_: *const clap_host, _: *const c_char) -> *const c_void {
    std::ptr::null()
}
unsafe extern "C" fn host_nothing(_: *const clap_host) {}
unsafe extern "C" fn host_callback(_: *const clap_host) {
    CALLBACKS.fetch_add(1, Ordering::Relaxed);
}

fn host() -> &'static clap_host {
    Box::leak(Box::new(clap_host {
        clap_version: CLAP_VERSION,
        host_data: std::ptr::null_mut(),
        name: c"test host".as_ptr(),
        vendor: c"".as_ptr(),
        url: c"".as_ptr(),
        version: c"0".as_ptr(),
        get_extension: Some(host_ext),
        request_restart: Some(host_nothing),
        request_process: Some(host_nothing),
        request_callback: Some(host_callback),
    }))
}

/// the input events: one Capture value, or none
struct Events(Option<clap_event_param_value>);

unsafe extern "C" fn ev_size(l: *const clap_input_events) -> u32 {
    (*((*l).ctx as *const Events)).0.is_some() as u32
}
unsafe extern "C" fn ev_get(l: *const clap_input_events, _: u32) -> *const clap_event_header {
    (*((*l).ctx as *const Events)).0.as_ref().map_or(std::ptr::null(), |e| &e.header)
}

fn capture(on: bool) -> clap_event_param_value {
    clap_event_param_value {
        header: clap_event_header { size: std::mem::size_of::<clap_event_param_value>() as u32, time: 0, space_id: CLAP_CORE_EVENT_SPACE_ID, type_: CLAP_EVENT_PARAM_VALUE, flags: 0 },
        param_id: 0,
        cookie: std::ptr::null_mut(),
        note_id: -1,
        port_index: -1,
        channel: -1,
        key: -1,
        value: if on { 1.0 } else { 0.0 },
    }
}

const RATE: f64 = 48000.0;
const N: usize = 256;

/// one block, in place as many hosts do: `l`, `r` in, out the same buffers; `at` the song's second when playing
unsafe fn block(p: *const clap_plugin, l: &mut [f32], r: &mut [f32], at: Option<f64>, ev: Option<clap_event_param_value>) {
    let events = Events(ev);
    let list = clap_input_events { ctx: &events as *const _ as *mut c_void, size: Some(ev_size), get: Some(ev_get) };
    let transport = clap_event_transport {
        header: clap_event_header { size: std::mem::size_of::<clap_event_transport>() as u32, time: 0, space_id: CLAP_CORE_EVENT_SPACE_ID, type_: CLAP_EVENT_TRANSPORT, flags: 0 },
        flags: CLAP_TRANSPORT_HAS_SECONDS_TIMELINE | if at.is_some() { CLAP_TRANSPORT_IS_PLAYING } else { 0 },
        song_pos_beats: 0,
        song_pos_seconds: (at.unwrap_or(0.0) * CLAP_SECTIME_FACTOR as f64) as i64,
        tempo: 120.0,
        tempo_inc: 0.0,
        loop_start_beats: 0,
        loop_end_beats: 0,
        loop_start_seconds: 0,
        loop_end_seconds: 0,
        bar_start: 0,
        bar_number: 0,
        tsig_num: 4,
        tsig_denom: 4,
    };
    let mut chans = [l.as_mut_ptr(), r.as_mut_ptr()];
    let buf = clap_audio_buffer { data32: chans.as_mut_ptr(), data64: std::ptr::null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
    let mut out = buf;
    let pr = clap_process {
        steady_time: -1,
        frames_count: N as u32,
        transport: &transport,
        audio_inputs: &buf,
        audio_outputs: &mut out,
        audio_inputs_count: 1,
        audio_outputs_count: 1,
        in_events: &list,
        out_events: std::ptr::null(),
    };
    assert_eq!(((*p).process.unwrap())(p, &pr), CLAP_PROCESS_CONTINUE);
}

unsafe fn make() -> *const clap_plugin {
    let f = (clap_entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr()) as *const clap_plugin_factory;
    assert!(!f.is_null());
    assert_eq!(((*f).get_plugin_count.unwrap())(f), 1);
    let d = ((*f).get_plugin_descriptor.unwrap())(f, 0);
    assert_eq!(CStr::from_ptr((*d).id).to_str().unwrap(), "pitch-editor.capture");
    let p = ((*f).create_plugin.unwrap())(f, host(), (*d).id);
    assert!(!p.is_null() && ((*p).init.unwrap())(p));
    assert!(((*p).activate.unwrap())(p, RATE, 1, 4096));
    assert!(((*p).start_processing.unwrap())(p));
    p
}

unsafe fn ext<T>(p: *const clap_plugin, id: &CStr) -> &'static T {
    let e = ((*p).get_extension.unwrap())(p, id.as_ptr()) as *const T;
    assert!(!e.is_null(), "{id:?}");
    &*e
}

struct Out(Vec<u8>);
unsafe extern "C" fn o_write(s: *const clap_ostream, b: *const c_void, n: u64) -> i64 {
    // a host that takes at most 1000 bytes at a time
    let n = n.min(1000) as usize;
    (*((*s).ctx as *mut Out)).0.extend_from_slice(std::slice::from_raw_parts(b as *const u8, n));
    n as i64
}
struct In(Vec<u8>, usize);
unsafe extern "C" fn i_read(s: *const clap_istream, b: *mut c_void, n: u64) -> i64 {
    let i = &mut *((*s).ctx as *mut In);
    let k = (n as usize).min(i.0.len() - i.1).min(777);
    std::ptr::copy_nonoverlapping(i.0[i.1..].as_ptr(), b as *mut u8, k);
    i.1 += k;
    k as i64
}

#[test]
fn captured_played_saved_and_loaded() {
    unsafe {
        let p = make();
        let ports: &clap_plugin_audio_ports = ext(p, CLAP_EXT_AUDIO_PORTS);
        assert_eq!(((ports.count.unwrap())(p, true), (ports.count.unwrap())(p, false)), (1, 1));
        let params: &clap_plugin_params = ext(p, CLAP_EXT_PARAMS);
        let mut v = -1.0;
        assert!((params.get_value.unwrap())(p, 0, &mut v) && v == 0.0);
        // the song from 2.0 s: a ramp on the left, silence on the right, Capture turned on in the first block
        let sig = |i: usize| ((i % 1000) as f32 / 1000.0) - 0.5;
        let start = (2.0 * RATE) as usize;
        let blocks = 40;
        for b in 0..blocks {
            let at = start + b * N;
            let mut l: Vec<f32> = (at..at + N).map(sig).collect();
            let mut r = vec![0.0f32; N];
            let want = l.clone();
            block(p, &mut l, &mut r, Some(at as f64 / RATE), (b == 0).then(|| capture(true)));
            assert_eq!(l, want, "heard as it is while capturing");
            if b == 0 {
                // the buffer comes from the main thread, asked for by the audio thread: the host calls back
                assert!(CALLBACKS.load(Ordering::Relaxed) >= 1);
                ((*p).on_main_thread.unwrap())(p);
            }
        }
        assert!((params.get_value.unwrap())(p, 0, &mut v) && v == 1.0);
        // Capture off (stopped): what was captured becomes the take
        let (mut l, mut r) = (vec![0.0; N], vec![0.0; N]);
        block(p, &mut l, &mut r, None, Some(capture(false)));
        ((*p).on_main_thread.unwrap())(p);
        // the first block came before the buffer: the take starts with the second
        let first = start + N;
        // played again over the same stretch: the take in place of the track (here: the track as captured, mono)
        let mut heard = Vec::new();
        for b in 0..blocks + 2 {
            let at = start + b * N;
            let (mut l, mut r) = (vec![0.9f32; N], vec![0.9f32; N]);
            block(p, &mut l, &mut r, Some(at as f64 / RATE), None);
            heard.push((at, l, r));
        }
        for (at, l, r) in &heard {
            for j in 0..N {
                let t = at + j;
                let want = if t >= first && t < start + blocks * N { sig(t) * 0.5 } else { 0.9 };
                assert!((l[j] - want).abs() < 1e-6 && (r[j] - want).abs() < 1e-6, "at {t}: {} {} want {want}", l[j], r[j]);
            }
        }
        // the state: saved through a stream that takes it in pieces, loaded into a new instance, which plays the same
        let st: &clap_plugin_state = ext(p, CLAP_EXT_STATE);
        let mut out = Out(Vec::new());
        let os = clap_ostream { ctx: &mut out as *mut _ as *mut c_void, write: Some(o_write) };
        assert!((st.save.unwrap())(p, &os));
        assert!(out.0.len() > (blocks - 1) * N * 4, "{} bytes", out.0.len());
        let q = make();
        let st2: &clap_plugin_state = ext(q, CLAP_EXT_STATE);
        let mut inp = In(out.0.clone(), 0);
        let is = clap_istream { ctx: &mut inp as *mut _ as *mut c_void, read: Some(i_read) };
        assert!((st2.load.unwrap())(q, &is));
        for (at, l0, _) in &heard {
            let (mut l, mut r) = (vec![0.9f32; N], vec![0.9f32; N]);
            block(q, &mut l, &mut r, Some(*at as f64 / RATE), None);
            assert_eq!(&l, l0, "the loaded instance at {at}");
        }
        // garbage is refused
        let mut bad = In(b"nonsense".to_vec(), 0);
        let is = clap_istream { ctx: &mut bad as *mut _ as *mut c_void, read: Some(i_read) };
        assert!(!(st2.load.unwrap())(q, &is));
        for p in [p, q] {
            ((*p).stop_processing.unwrap())(p);
            ((*p).deactivate.unwrap())(p);
            ((*p).destroy.unwrap())(p);
        }
    }
}

/// a project loaded with the host's project, no window open: the render with its edits plays, made on another thread
#[test]
fn a_saved_project_plays_rendered() {
    unsafe {
        let p = make();
        // 2 s of A3 (five harmonics), its f0, and a project with the note up a semitone
        let rate = RATE as u32;
        let mut ph = 0f64;
        let take: Vec<f32> = (0..2 * rate as usize)
            .map(|_| {
                ph += 2.0 * std::f64::consts::PI * 220.0 / RATE;
                ((1..=5).map(|k| (ph * k as f64).sin() / k as f64).sum::<f64>() * 0.2) as f32
            })
            .collect();
        let f0 = vec![220.0; 200];
        let project = r#"{"version":1,"scale":null,"notes":[{"a":10,"b":190,"pitch":57,"shift":100,"mod":1,"drift":1,"gain":0}],"bumps":[]}"#.to_string();
        let want = pitch_editor::render_project(&take, rate, &f0, &project).unwrap();
        assert!(want.iter().zip(&take).any(|(a, b)| (a - b).abs() > 1e-3), "the edit changes the sound");
        let at = RATE as usize; // the take from 1 s on the song
        let saved = pitch_editor_plugin::state::Saved { rate, at: at as u64, take: take.clone(), f0, project };
        let st: &clap_plugin_state = ext(p, CLAP_EXT_STATE);
        let mut inp = In(saved.to_bytes(), 0);
        let is = clap_istream { ctx: &mut inp as *mut _ as *mut c_void, read: Some(i_read) };
        assert!((st.load.unwrap())(p, &is));
        // played from 1.5 s on the song: the take at once, the render once the thread is done (within 5 s)
        let from = at + rate as usize / 2;
        let t0 = std::time::Instant::now();
        let mut got = Vec::new();
        while t0.elapsed().as_secs() < 5 {
            let (mut l, mut r) = (vec![0.0; N], vec![0.0; N]);
            block(p, &mut l, &mut r, Some(from as f64 / RATE), None);
            if (0..N).all(|j| (l[j] - want[from - at + j]).abs() < 1e-6) {
                got = l;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!got.is_empty(), "the render never came");
        ((*p).deactivate.unwrap())(p);
        ((*p).destroy.unwrap())(p);
    }
}

/// the time `process` takes on denormal input against normal input (the validator's figure includes making its own
/// denormal input); run in release: cargo test --release -p pitch-editor-plugin -- --ignored denormal --nocapture
#[test]
#[ignore]
fn denormal_input_costs_nothing_extra() {
    unsafe {
        let p = make();
        let time = |v: f32| {
            let (mut l, mut r) = (vec![v; N], vec![-v; N]);
            let t = std::time::Instant::now();
            for b in 0..20000 {
                l.iter_mut().for_each(|x| *x = v);
                r.iter_mut().for_each(|x| *x = -v);
                block(p, &mut l, &mut r, Some((b * N) as f64 / RATE), None);
            }
            t.elapsed().as_secs_f64()
        };
        let (a, b) = (time(0.25), time(f32::MIN_POSITIVE / 3.0));
        let (a, b) = ((a + time(0.25)) / 2.0, (b + time(f32::MIN_POSITIVE / 3.0)) / 2.0);
        eprintln!("normal {:.1} ms, denormal {:.1} ms: {:.2}x", a * 1e3, b * 1e3, b / a);
        assert!(b / a < 1.3);
        ((*p).destroy.unwrap())(p);
    }
}
