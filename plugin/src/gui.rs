//! The plug-in's window: the editor (the same as the standalone one) inside the host's window, through baseview and
//! egui. Above it a strip with the Capture button. The editor works on the captured take; while nothing is captured
//! the strip says how to capture. Playback is the host's: the editor's render plays over the take's stretch when the
//! host plays, the playhead follows the host, auditioning sounds through the plug-in's output. Bound to an ARA
//! document, the editor works on an audio modification instead (the whole source as the take; the one of the DAW's
//! selection, or chosen from a menu in the strip) and its render plays wherever the modification's regions play.
use crate::clap::{gui_of, HostPtr, Inner};
use baseview::dpi::PhysicalSize;
use clap_sys::ext::gui::*;
use clap_sys::plugin::clap_plugin;
use kotone::{App, OnChange, Output, Source};
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};
use std::ffi::{c_char, CStr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

const DEFAULT: (u32, u32) = (1200, 700);

/// PE_LOG=FILE: the window's calls from the host and their results, appended (for finding out what a host does)
pub fn log(msg: &str) {
    if let Some(f) = std::env::var_os("PE_LOG") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            let _ = writeln!(f, "{t:.3} {msg}");
        }
    }
}
const MIN: (u32, u32) = (640, 400);

#[cfg(target_os = "linux")]
const API: &CStr = CLAP_WINDOW_API_X11;
#[cfg(target_os = "windows")]
const API: &CStr = CLAP_WINDOW_API_WIN32;
#[cfg(target_os = "macos")]
const API: &CStr = CLAP_WINDOW_API_COCOA;

/// An open window. CLAP's sizes are the screen's pixels (Windows, X11): the editor's own size times the host's scale
/// (set_scale: 1.75 on a Windows screen at 175 %; none: 1)
pub struct Gui {
    window: Option<baseview::Window>,
    /// the editor's size at scale 1
    logical: (f64, f64),
    /// the host's scale (f64 bits; 0: none given), shared with the editor, which zooms by it
    scale: Arc<AtomicU64>,
    /// a scale given to an open window, not yet zoomed to: the editor's zoom resizes the window by it, so a size
    /// the host sets meanwhile is kept but not applied (applied too, the window would grow twice)
    pending: Arc<AtomicBool>,
}

impl Gui {
    fn scale(&self) -> f64 {
        let s = f64::from_bits(self.scale.load(Ordering::Relaxed));
        if s > 0.0 { s } else { 1.0 }
    }

    /// the size in the screen's pixels
    fn physical(&self) -> (u32, u32) {
        let s = self.scale();
        ((self.logical.0 * s).round() as u32, (self.logical.1 * s).round() as u32)
    }
}

impl Gui {
    pub fn main_thread_callback(&self) {
        if let Some(w) = &self.window {
            w.host_main_thread_callback();
        }
    }
}

/// the editor's sound through the plug-in: the render in place of the take, the host's place as the playhead
struct HostOutput {
    inner: Arc<Inner>,
    at: usize,
}

impl Output for HostOutput {
    fn play(&self, buf: Arc<Vec<f32>>, _rate: u32, _from: f64) {
        // (starting the host's transport is the host's: the editor's render is put in place for when it plays)
        self.swap(buf);
    }
    fn swap(&self, buf: Arc<Vec<f32>>) {
        self.inner.play(self.at, buf);
    }
    fn stop(&self) {}
    fn state(&self) -> (bool, f64) {
        let s = &self.inner.shared;
        let rate = self.inner.rate().max(1.0);
        (s.playing.load(Ordering::Relaxed), (s.position.load(Ordering::Relaxed) - self.at as i64).max(0) as f64 / rate)
    }
    fn cue(&self, sound: Arc<Vec<f32>>, rate: u32) {
        *self.inner.shared.cue.lock().unwrap() = Some(Arc::new(kotone::resample(&sound, rate as f64, self.inner.rate())));
    }
    fn describe(&self) -> String {
        kotone::settings().lang.text().daw.into()
    }
}

/// the editor's sound in ARA: the render becomes the modification's, the playhead is the song's place in its source
struct AraOutput {
    inner: Arc<Inner>,
    modification: u64,
}

impl Output for AraOutput {
    fn play(&self, buf: Arc<Vec<f32>>, _rate: u32, _from: f64) {
        self.swap(buf);
    }
    fn swap(&self, buf: Arc<Vec<f32>>) {
        crate::ara::set_render(self.modification, buf);
    }
    fn stop(&self) {}
    fn state(&self) -> (bool, f64) {
        let s = &self.inner.shared;
        let song = s.position.load(Ordering::Relaxed).max(0) as f64 / self.inner.rate().max(1.0);
        match crate::ara::source_time(self.modification, song) {
            Some(t) if s.playing.load(Ordering::Relaxed) => (true, t),
            _ => (false, 0.0),
        }
    }
    fn cue(&self, sound: Arc<Vec<f32>>, rate: u32) {
        *self.inner.shared.cue.lock().unwrap() = Some(Arc::new(kotone::resample(&sound, rate as f64, self.inner.rate())));
    }
    fn describe(&self) -> String {
        kotone::settings().lang.text().daw.into()
    }
}

/// the editor on the window's thread; it is made there (in `ui`) and stays there
/// (tests) PE_ARA_TEST_EDIT applied: once per process, not again when the window is opened again
static TEST_EDITED: AtomicBool = AtomicBool::new(false);

struct NotSent(App);
// Safety: the App is created, used and dropped on the window's thread only; the Editor is moved to that thread
// before it holds one (the field is None until then).
unsafe impl Send for NotSent {}

struct Editor {
    /// frames drawn (PE_SHOT=PREFIX: PREFIX-<instance>.raw, the window's pixels read back from OpenGL after the 90th, for tests; a host's
    /// screenshot does not see an OpenGL child window)
    frames: u64,
    inner: Arc<Inner>,
    app: Option<NotSent>,
    gen: u64,
    ctx: Option<egui::Context>,
    lang: kotone::text::Lang,
    /// the host's scale and whether a change of it waits for this zoom (see Gui)
    scale: Arc<AtomicU64>,
    pending: Arc<AtomicBool>,
    /// ARA: the modification open (and its edits' generation then), and the one the user chose in the strip
    ara_open: Option<(u64, u64)>,
    ara_chosen: Option<u64>,
    /// what the clip menu listed last (logged when it changes)
    ara_menu: String,
    /// (tests) the editor was opened again with its undo history
    ara_history_back: bool,
}

impl Editor {
    /// the editor on the document's take (none while nothing is captured)
    fn open(&mut self, ctx: &egui::Context) {
        let (x, rate, f0, project, at) = {
            let d = self.inner.doc.lock().unwrap();
            if d.take.is_empty() {
                self.app = None;
                return;
            }
            (d.take.iter().map(|v| *v as f64).collect::<Vec<f64>>(), d.rate, d.f0.clone(), d.project.clone(), d.at as usize)
        };
        let source = Source::Audio { name: "擷取".into(), x, rate, f0: (!f0.is_empty()).then_some(f0), project: (!project.is_empty()).then_some(project) };
        let (out, hook) = (self.inner.clone(), self.inner.clone());
        let on_change: OnChange = Box::new(move |p: &str, f0: &[f64]| hook.edited(p, f0));
        let open_output = Box::new(move || Ok(Box::new(HostOutput { inner: out.clone(), at }) as Box<dyn Output>));
        self.app = Some(NotSent(App::new(ctx, source, self.inner.models.clone(), open_output, Some(on_change))));
    }

    /// ARA: the editor on the chosen (else the suggested) modification, made again when that changes or its edits
    /// came from elsewhere; none while its source is not read yet
    fn follow_ara(&mut self, ctx: &egui::Context) {
        let want = self.ara_chosen.filter(|k| crate::ara::generation(*k).is_some()).or_else(|| self.inner.renderer.suggested());
        let Some(k) = want else {
            self.keep_history();
            self.app = None;
            self.ara_open = None;
            return;
        };
        let gen = crate::ara::generation(k).unwrap_or(0);
        if self.ara_open == Some((k, gen)) && self.app.is_some() {
            // tests: PE_ARA_TEST_EDIT=STATE (a saved state's project and f0) applied once, a while after opening
            // (PE_ARA_TEST_EDIT_IN_EDITOR: made in the editor instead, as the user would; PE_ARA_TEST_UNDO: once the
            // window was opened again with its undo history, one step undone there)
            if self.frames > 60 && !TEST_EDITED.load(Ordering::Relaxed) {
                if let Some(saved) = std::env::var_os("PE_ARA_TEST_EDIT").and_then(|f| std::fs::read(f).ok()).and_then(|b| crate::state::Saved::from_bytes(&b)) {
                    let done = if std::env::var_os("PE_ARA_TEST_EDIT_IN_EDITOR").is_some() {
                        self.app.as_mut().is_some_and(|a| a.0.edit(&saved.project))
                    } else {
                        crate::ara::test_edit(k, &saved.project, &saved.f0);
                        self.inner.mark_dirty();
                        true
                    };
                    if done {
                        TEST_EDITED.store(true, Ordering::Relaxed);
                        log(&format!("ara: test edit applied to {k:#x}"));
                    }
                }
            }
            if self.ara_history_back && std::env::var_os("PE_ARA_TEST_UNDO").is_some() && self.app.as_mut().is_some_and(|a| a.0.undo()) {
                self.ara_history_back = false;
                log(&format!("ara: test undo applied to {k:#x}"));
            }
            return;
        }
        let Some(take) = crate::ara::take(k) else {
            self.keep_history();
            self.app = None;
            return;
        };
        self.keep_history();
        log(&format!("ara: editor on {k:#x} gen {gen}"));
        self.ara_open = Some((k, gen));
        let x = take.samples.iter().map(|v| *v as f64).collect::<Vec<f64>>();
        let name = if take.name.is_empty() { "ARA".to_string() } else { take.name.clone() };
        let source = Source::Audio { name, x, rate: take.rate, f0: (!take.f0.is_empty()).then_some(take.f0), project: (!take.project.is_empty()).then_some(take.project) };
        let (out, hook) = (self.inner.clone(), self.inner.clone());
        let on_change: OnChange = Box::new(move |p: &str, f0: &[f64]| {
            crate::ara::edited(k, p, f0);
            hook.mark_dirty();
        });
        let open_output = Box::new(move || Ok(Box::new(AraOutput { inner: out.clone(), modification: k }) as Box<dyn Output>));
        let mut app = App::new(ctx, source, self.inner.models.clone(), open_output, Some(on_change));
        app.live_output();
        // the undo and redo lists from when this take's window was last open
        if let Some(h) = crate::ara::history(k, gen) {
            log(&format!("ara: undo history of {k:#x} back"));
            app.set_history(h);
            self.ara_history_back = true;
        }
        self.app = Some(NotSent(app));
    }

    /// ARA: the open editor's last render handed over, its undo and redo lists kept with its modification for when it
    /// is opened again
    fn keep_history(&mut self) {
        if let (Some((k, gen)), Some(NotSent(app))) = (self.ara_open, &mut self.app) {
            app.finish_renders();
            let h = app.history();
            if !h.is_empty() {
                crate::ara::keep_history(k, gen, h);
            }
        }
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        self.keep_history();
    }
}

impl egui_baseview::App for Editor {
    fn build(&mut self, ctx: egui::Context, _frame: &mut egui_baseview::Frame) -> Result<(), baseview::HandlerError> {
        log("editor built");
        // the typeface before anything is drawn (the strip shows words before an editor exists)
        kotone::install_fonts(&ctx, kotone::settings().face);
        self.ctx = Some(ctx);
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut egui_baseview::Frame) {
        let ctx = ui.ctx().clone();
        self.frames += 1;
        // (PE_LOG: the keys and clicks the window gets, to see what a host lets through)
        if std::env::var_os("PE_LOG").is_some() {
            ctx.input(|i| {
                for e in &i.events {
                    match e {
                        egui::Event::Key { key, pressed: true, modifiers, .. } => log(&format!("key {key:?} {modifiers:?}")),
                        egui::Event::PointerButton { button, pressed: true, pos, .. } => log(&format!("click {button:?} at {pos:?}")),
                        egui::Event::WindowFocused(f) => log(&format!("focused {f}")),
                        _ => {}
                    }
                }
            });
        }
        // the host's scale: what the system's own scale (baseview's) does not already give, as egui's zoom (a zoom
        // changed here resizes the window by as much, which is what the host asked for)
        let s = f64::from_bits(self.scale.load(Ordering::Relaxed));
        if s > 0.0 {
            let native = ctx.native_pixels_per_point().unwrap_or(1.0);
            let z = (s as f32 / native).max(0.25);
            if (ctx.zoom_factor() - z).abs() > 0.01 {
                log(&format!("zoom {} -> {z} (host scale {s}, system {native})", ctx.zoom_factor()));
                ctx.set_zoom_factor(z);
            }
            self.pending.store(false, Ordering::Relaxed);
        }
        if self.frames == 90 {
            if let Some(base) = std::env::var_os("PE_SHOT") {
                // one file per instance: PE_SHOT-<instance>.raw
                let path = format!("{}-{:x}.raw", base.to_string_lossy(), Arc::as_ptr(&self.inner) as usize);
                // the last frame, still in the front buffer
                use egui_glow::glow::HasContext;
                let gl = frame.gl();
                let (r, ppp) = (ctx.content_rect(), ctx.pixels_per_point());
                // (the renderer leaves its context not current between frames)
                let glc = frame.baseview_window().gl_context();
                unsafe {
                    if let Some(c) = &glc {
                        let _ = c.make_current();
                    }
                    let (w, h) = (((r.width() * ppp).round() as i32).max(1), ((r.height() * ppp).round() as i32).max(1));
                    let mut px = vec![0u8; (w * h * 4) as usize];
                    // the back buffer (where a swap that copies leaves the last frame), else the front one
                    for which in [egui_glow::glow::BACK, egui_glow::glow::FRONT] {
                        gl.read_buffer(which);
                        gl.read_pixels(0, 0, w, h, egui_glow::glow::RGBA, egui_glow::glow::UNSIGNED_BYTE, egui_glow::glow::PixelPackData::Slice(Some(&mut px)));
                        if px.chunks(4).any(|p| p[0] > 8 || p[1] > 8 || p[2] > 8) {
                            log(&format!("read from {}", if which == egui_glow::glow::BACK { "back" } else { "front" }));
                            break;
                        }
                    }
                    gl.read_buffer(egui_glow::glow::BACK);
                    let mut out = format!("PE1 {w} {h}\n").into_bytes();
                    for row in (0..h as usize).rev() {
                        out.extend_from_slice(&px[row * w as usize * 4..(row + 1) * w as usize * 4]);
                    }
                    let _ = std::fs::write(path, out);
                    log(&format!("shot {w}x{h}"));
                    if let Some(c) = &glc {
                        let _ = c.make_not_current();
                    }
                }
            }
        }
        if self.frames == 1 {
            log(&format!("first frame {:?}", ctx.content_rect()));
        }
        let ara = self.inner.renderer.bound.load(Ordering::Relaxed);
        if ara {
            if self.frames % 15 == 1 {
                self.follow_ara(&ctx);
            }
        } else {
            let g = self.inner.take_gen.load(Ordering::Relaxed);
            if g != self.gen || (self.app.is_none() && self.gen == u64::MAX) {
                self.gen = g;
                self.open(&ctx);
            }
        }
        let armed = self.inner.shared.armed.load(Ordering::Relaxed);
        // the words: the editor's language (its settings, else the system's; read again now and then, so a change made
        // in the standalone window comes over)
        if self.frames % 60 == 1 {
            self.lang = kotone::settings().lang;
        }
        let t = self.lang.text();
        egui::Panel::top("capture").exact_size(34.0).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                if ara {
                    // the audio to edit, when there is more than one (the editor follows the DAW's selection otherwise)
                    let list = crate::ara::editable(self.inner.renderer.document());
                    let open = self.ara_open.map(|o| o.0);
                    let names = list.iter().map(|e| e.1.as_str()).collect::<Vec<_>>().join(", ");
                    if names != self.ara_menu {
                        log(&format!("ara: menu [{names}] of instance {:p} in document {:x?}", Arc::as_ptr(&self.inner.renderer), self.inner.renderer.document()));
                        self.ara_menu = names;
                    }
                    if list.len() > 1 {
                        let current = list.iter().find(|e| Some(e.0) == open).map(|e| e.1.clone()).unwrap_or_default();
                        egui::ComboBox::from_id_salt("clip").selected_text(current).show_ui(ui, |ui| {
                            for (k, name) in &list {
                                if ui.selectable_label(Some(*k) == open, name).clicked() {
                                    self.ara_chosen = Some(*k);
                                    self.frames = 0;
                                }
                            }
                        }).response.on_hover_text(t.clip_tip);
                    }
                    if self.app.is_none() {
                        ui.label(t.waiting);
                    }
                } else {
                    let label = if armed { format!("● {}", t.transferring) } else { format!("○ {}", t.transfer) };
                    if ui.selectable_label(armed, label).on_hover_text(t.transfer_tip).clicked() {
                        self.inner.capture_from_editor(!armed);
                    }
                }
            });
        });
        match &mut self.app {
            Some(a) => a.0.frame(ui),
            None => {
                egui::CentralPanel::default().show(ui, |_| {});
            }
        }
        // the host's playhead moves without input: keep drawing while it plays (tests: also until PE_ARA_TEST_EDIT and
        // PE_ARA_TEST_UNDO are applied, which happens in frames, after an analysis that may take seconds)
        let test_pending = std::env::var_os("PE_ARA_TEST_EDIT").is_some() && (!TEST_EDITED.load(Ordering::Relaxed) || (self.ara_history_back && std::env::var_os("PE_ARA_TEST_UNDO").is_some()));
        if self.inner.shared.playing.load(Ordering::Relaxed) || armed || test_pending || (self.frames < 100 && std::env::var_os("PE_SHOT").is_some()) {
            ctx.request_repaint();
        }
    }
}

/// the host's window, for baseview
struct Parent(RawWindowHandle);

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        Ok(unsafe { WindowHandle::borrow_raw(self.0) })
    }
}

/// X11: baseview's window thread asks for the main thread through the host
struct Caller(HostPtr);

impl baseview::host::HostMainThreadCaller for Caller {
    fn call_main_thread(&mut self) {
        self.0.request_callback();
    }
}

fn parent_of(w: &clap_window) -> Option<RawWindowHandle> {
    unsafe {
        #[cfg(target_os = "linux")]
        {
            if w.specific.x11 == 0 {
                return None;
            }
            Some(RawWindowHandle::Xlib(raw_window_handle::XlibWindowHandle::new(w.specific.x11 as _)))
        }
        #[cfg(target_os = "windows")]
        {
            let h = std::num::NonZeroIsize::new(w.specific.win32 as isize)?;
            Some(RawWindowHandle::Win32(raw_window_handle::Win32WindowHandle::new(h)))
        }
        #[cfg(target_os = "macos")]
        {
            let v = std::ptr::NonNull::new(w.specific.cocoa)?;
            Some(RawWindowHandle::AppKit(raw_window_handle::AppKitWindowHandle::new(v)))
        }
    }
}

// ---- the extension

unsafe extern "C" fn is_api_supported(_: *const clap_plugin, api: *const c_char, floating: bool) -> bool {
    !floating && !api.is_null() && CStr::from_ptr(api) == API
}

unsafe extern "C" fn get_preferred_api(_: *const clap_plugin, api: *mut *const c_char, floating: *mut bool) -> bool {
    *api = API.as_ptr();
    *floating = false;
    true
}

unsafe extern "C" fn create(p: *const clap_plugin, api: *const c_char, floating: bool) -> bool {
    if !is_api_supported(p, api, floating) {
        return false;
    }
    let (gui, _) = gui_of(p);
    *gui = Some(Gui { window: None, logical: (DEFAULT.0 as f64, DEFAULT.1 as f64), scale: Arc::new(AtomicU64::new(0)), pending: Arc::new(AtomicBool::new(false)) });
    log(&format!("create {:?} floating {floating} for {p:p}", CStr::from_ptr(api)));
    true
}

unsafe extern "C" fn destroy(p: *const clap_plugin) {
    log(&format!("destroy {p:p}"));
    let (gui, _) = gui_of(p);
    if let Some(w) = gui.take().and_then(|g| g.window) {
        w.close();
    }
    log("destroyed");
}

unsafe extern "C" fn set_scale(p: *const clap_plugin, scale: f64) -> bool {
    log(&format!("set_scale {scale}"));
    let (gui, _) = gui_of(p);
    let Some(g) = gui.as_mut() else { return false };
    if !(0.25..=8.0).contains(&scale) {
        return false;
    }
    let was = g.scale();
    g.scale.store(scale.to_bits(), Ordering::Relaxed);
    // an open window: the editor zooms on its next frame, which resizes it
    if g.window.is_some() && (was - scale).abs() > 1e-6 {
        g.pending.store(true, Ordering::Relaxed);
    }
    true
}

unsafe extern "C" fn get_size(p: *const clap_plugin, w: *mut u32, h: *mut u32) -> bool {
    let (gui, _) = gui_of(p);
    let (a, b) = gui.as_ref().map_or(DEFAULT, |g| g.physical());
    (*w, *h) = (a, b);
    log(&format!("get_size {a}x{b}"));
    true
}

unsafe extern "C" fn can_resize(_: *const clap_plugin) -> bool {
    true
}

unsafe extern "C" fn get_resize_hints(_: *const clap_plugin, hints: *mut clap_gui_resize_hints) -> bool {
    *hints = clap_gui_resize_hints { can_resize_horizontally: true, can_resize_vertically: true, preserve_aspect_ratio: false, aspect_ratio_width: 0, aspect_ratio_height: 0 };
    true
}

unsafe extern "C" fn adjust_size(p: *const clap_plugin, w: *mut u32, h: *mut u32) -> bool {
    let (gui, _) = gui_of(p);
    let s = gui.as_ref().map_or(1.0, |g| g.scale());
    (*w, *h) = ((*w).max((MIN.0 as f64 * s) as u32), (*h).max((MIN.1 as f64 * s) as u32));
    true
}

unsafe extern "C" fn set_size(p: *const clap_plugin, w: u32, h: u32) -> bool {
    let (gui, _) = gui_of(p);
    log(&format!("set_size {w}x{h}"));
    let Some(g) = gui.as_mut() else { return false };
    let s = g.scale();
    g.logical = ((w as f64 / s).max(MIN.0 as f64), (h as f64 / s).max(MIN.1 as f64));
    let (pw, ph) = g.physical();
    if let (Some(win), false) = (&g.window, g.pending.load(Ordering::Relaxed)) {
        let _ = win.resize(PhysicalSize::new(pw, ph));
    }
    true
}

unsafe extern "C" fn set_parent(p: *const clap_plugin, window: *const clap_window) -> bool {
    let (gui, inner) = gui_of(p);
    let (Some(g), Some(raw)) = (gui.as_mut(), window.as_ref().and_then(parent_of)) else { return false };
    let parent = Parent(raw);
    let (pw, ph) = g.physical();
    // (zoomed by the host's scale from the start, the system's scale taken as 1: corrected on the first frame if not)
    let settings = egui_baseview::EguiWindowSettings::new().with_title("Kotone").with_size(PhysicalSize::new(pw, ph)).with_resizable(true).with_parent(&parent).with_zoom_factor(g.scale() as f32);
    let host = baseview::host::Host::new().with_main_thread(Caller(inner.host));
    let editor = Editor { frames: 0, lang: kotone::settings().lang, inner, app: None, gen: u64::MAX, ctx: None, scale: g.scale.clone(), pending: g.pending.clone(), ara_open: None, ara_chosen: None, ara_menu: String::new(), ara_history_back: false };
    let r = egui_baseview::EguiWindow::create_with_host(settings, editor, Some(host));
    log(&format!("set_parent {raw:?} size {pw}x{ph} scale {}: {:?}", g.scale(), r.as_ref().map(|w| w.size())));
    match r {
        Ok(w) => {
            g.window = Some(w);
            true
        }
        Err(_) => false,
    }
}

unsafe extern "C" fn set_transient(_: *const clap_plugin, _: *const clap_window) -> bool {
    false
}

unsafe extern "C" fn suggest_title(_: *const clap_plugin, _: *const c_char) {}

unsafe extern "C" fn show(p: *const clap_plugin) -> bool {
    let (gui, _) = gui_of(p);
    let r = gui.as_ref().and_then(|g| g.window.as_ref()).map(|w| w.show());
    log(&format!("show: {r:?}"));
    r.is_some_and(|r| r.is_ok())
}

unsafe extern "C" fn hide(p: *const clap_plugin) -> bool {
    log("hide");
    let (gui, _) = gui_of(p);
    gui.as_ref().and_then(|g| g.window.as_ref()).is_some_and(|w| w.hide().is_ok())
}

pub static GUI: clap_plugin_gui = clap_plugin_gui {
    is_api_supported: Some(is_api_supported),
    get_preferred_api: Some(get_preferred_api),
    create: Some(create),
    destroy: Some(destroy),
    set_scale: Some(set_scale),
    get_size: Some(get_size),
    can_resize: Some(can_resize),
    get_resize_hints: Some(get_resize_hints),
    adjust_size: Some(adjust_size),
    set_size: Some(set_size),
    set_parent: Some(set_parent),
    set_transient: Some(set_transient),
    suggest_title: Some(suggest_title),
    show: Some(show),
    hide: Some(hide),
};
