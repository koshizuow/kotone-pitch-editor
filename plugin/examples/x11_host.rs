//! A bare X11 host to see the plug-in's window (Linux): a window of its own as the parent, the plug-in made through
//! its C entry, a state loaded (a take and its f0), the editor opened in the window, a few seconds of the host's
//! main-thread callbacks and playing blocks, then the screen saved with ImageMagick's `import`.
//!
//!     cargo run -p pitch-editor-plugin --example x11_host -- TAKE.wav F0.f64 OUT.png [SECONDS]
//! (on a virtual screen: xvfb-run -a -s "-screen 0 1280x800x24" …; PE_MODELS as for the plug-in;
//! PE_CLAP=FILE.clap loads that file as a host does, instead of the plug-in built into this program;
//! PE_HOST_SCALE=1.75 gives the window that scale before it opens, PE_HOST_SCALE_LATE=1.75 after)
use clap_sys::ext::gui::*;
use clap_sys::ext::state::*;
use clap_sys::factory::plugin_factory::*;
use clap_sys::host::clap_host;
use clap_sys::stream::clap_istream;
use clap_sys::version::CLAP_VERSION;
use pitch_editor_plugin::clap::clap_entry;
use pitch_editor_plugin::state::Saved;
use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;

static CALLBACK: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn host_ext(_: *const clap_host, _: *const c_char) -> *const c_void {
    std::ptr::null()
}
unsafe extern "C" fn host_nothing(_: *const clap_host) {}
unsafe extern "C" fn host_callback(_: *const clap_host) {
    CALLBACK.store(true, Ordering::Relaxed);
}

struct In(Vec<u8>, usize);
unsafe extern "C" fn i_read(s: *const clap_istream, b: *mut c_void, n: u64) -> i64 {
    let i = &mut *((*s).ctx as *mut In);
    let k = (n as usize).min(i.0.len() - i.1);
    std::ptr::copy_nonoverlapping(i.0[i.1..].as_ptr(), b as *mut u8, k);
    i.1 += k;
    k as i64
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut r = hound::WavReader::open(&a[1]).expect("wav");
    let spec = r.spec();
    let take: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().map(|s| s.unwrap()).collect(),
        hound::SampleFormat::Int => {
            let k = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().map(|s| s.unwrap() as f32 * k).collect()
        }
    };
    let take: Vec<f32> = take.chunks(spec.channels as usize).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect();
    let f0: Vec<f64> = std::fs::read(&a[2]).unwrap().chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect();
    let seconds: f64 = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(6.0);
    let saved = Saved { rate: spec.sample_rate, at: 0, take, f0, project: String::new() };

    let (conn, n) = x11rb::connect(None).expect("an X display");
    let screen = &conn.setup().roots[n];
    let win = conn.generate_id().unwrap();
    conn.create_window(x11rb::COPY_DEPTH_FROM_PARENT, win, screen.root, 0, 0, 2200, 1300, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new().background_pixel(screen.black_pixel)).unwrap();
    conn.map_window(win).unwrap();
    conn.flush().unwrap();

    unsafe {
        let host = Box::leak(Box::new(clap_host {
            clap_version: CLAP_VERSION,
            host_data: std::ptr::null_mut(),
            name: c"x11 host".as_ptr(),
            vendor: c"".as_ptr(),
            url: c"".as_ptr(),
            version: c"0".as_ptr(),
            get_extension: Some(host_ext),
            request_restart: Some(host_nothing),
            request_process: Some(host_nothing),
            request_callback: Some(host_callback),
        }));
        let lib = std::env::var("PE_CLAP").ok().map(|p| libloading::Library::new(p).expect("the .clap file"));
        let entry: &clap_sys::entry::clap_plugin_entry = match &lib {
            Some(l) => &**l.get::<*const clap_sys::entry::clap_plugin_entry>(b"clap_entry").expect("clap_entry"),
            None => &clap_entry,
        };
        let path = std::ffi::CString::new(std::env::var("PE_CLAP").unwrap_or_default()).unwrap();
        assert!((entry.init.unwrap())(path.as_ptr()));
        let f = (entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr()) as *const clap_plugin_factory;
        let d = ((*f).get_plugin_descriptor.unwrap())(f, 0);
        let p = ((*f).create_plugin.unwrap())(f, host, (*d).id);
        assert!(((*p).init.unwrap())(p));
        assert!(((*p).activate.unwrap())(p, spec.sample_rate as f64, 1, 4096));
        let st = &*(((*p).get_extension.unwrap())(p, CLAP_EXT_STATE.as_ptr()) as *const clap_plugin_state);
        let mut inp = In(saved.to_bytes(), 0);
        let is = clap_istream { ctx: &mut inp as *mut _ as *mut c_void, read: Some(i_read) };
        assert!((st.load.unwrap())(p, &is), "state");
        let gui = &*(((*p).get_extension.unwrap())(p, CLAP_EXT_GUI.as_ptr()) as *const clap_plugin_gui);
        assert!((gui.is_api_supported.unwrap())(p, CLAP_WINDOW_API_X11.as_ptr(), false));
        assert!((gui.create.unwrap())(p, CLAP_WINDOW_API_X11.as_ptr(), false));
        let scale = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<f64>().ok());
        if let Some(s) = scale("PE_HOST_SCALE") {
            assert!((gui.set_scale.unwrap())(p, s));
        }
        let (mut gw, mut gh) = (0u32, 0u32);
        assert!((gui.get_size.unwrap())(p, &mut gw, &mut gh));
        println!("size asked for {gw} x {gh}");
        assert!((gui.set_size.unwrap())(p, gw, gh));
        let w = clap_window { api: CLAP_WINDOW_API_X11.as_ptr(), specific: clap_window_handle { x11: win as _ } };
        assert!((gui.set_parent.unwrap())(p, &w), "set_parent");
        assert!((gui.show.unwrap())(p), "show");
        if let Some(s) = scale("PE_HOST_SCALE_LATE") {
            assert!((gui.set_scale.unwrap())(p, s));
            let (mut gw, mut gh) = (0u32, 0u32);
            assert!((gui.get_size.unwrap())(p, &mut gw, &mut gh));
            println!("after the late scale: {gw} x {gh}");
            assert!((gui.set_size.unwrap())(p, gw, gh));
        }
        let t0 = std::time::Instant::now();
        while t0.elapsed().as_secs_f64() < seconds {
            if CALLBACK.swap(false, Ordering::Relaxed) {
                ((*p).on_main_thread.unwrap())(p);
            }
            while let Ok(Some(_)) = conn.poll_for_event() {}
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let ok = std::process::Command::new("import").args(["-window", "root", &a[3]]).status().map(|s| s.success()).unwrap_or(false);
        (gui.destroy.unwrap())(p);
        ((*p).deactivate.unwrap())(p);
        ((*p).destroy.unwrap())(p);
        (entry.deinit.unwrap())();
        drop(lib);
        println!("{} after {seconds} s", if ok { "saved the screen" } else { "could not save the screen" });
    }
}
