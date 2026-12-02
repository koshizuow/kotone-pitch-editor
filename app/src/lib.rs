//! The pitch editor: a take's notes on a piano roll, moved by hand. The editor itself (`App`) draws into any egui
//! context and plays through an `Output`: the standalone window (main.rs, feature `standalone`: eframe and the
//! system's output through cpal) or a plug-in (the host's audio).
//!
//! MODEL_DIR holds rmvpe.ncnn.param / .bin. The f0 is kept in the cache folder per take.
//! PE_SHOT=FILE: once the take shows, the window's pixels to FILE (a line `PE1 w h`, then RGBA) and quit;
//! PE_DEMO=SECONDS: the note there up a semitone and selected (both for the tests).
//! Tools: 1 pitch, 2 vibrato, 3 drift, 4 gain, 5 scissors, 6 push (a soft, Gaussian push on the pitch: drag on the
//! curve; [ and ] its width; Delete removes the selected one). Look: direction C (near black, the notes as contours).
#[cfg(feature = "standalone")]
pub mod audio;
pub mod text;

use text::{fill, Lang, Text};

use egui::{Color32, Key, Pos2, Rect, Sense, Stroke, Vec2};
use std::sync::Arc;

/// Where the editor's sound goes: a buffer (mono at the take's rate) played from a place, swapped at the same
/// place, stopped; the place read back; a short sound over it to audition a pitch (a tone, or a note as edited)
pub trait Output {
    fn play(&self, buf: Arc<Vec<f32>>, rate: u32, from: f64);
    fn swap(&self, buf: Arc<Vec<f32>>);
    fn stop(&self);
    /// (playing, seconds)
    fn state(&self) -> (bool, f64);
    /// `sound` (mono at `rate`) over whatever plays; a new one cuts the last
    fn cue(&self, sound: Arc<Vec<f32>>, rate: u32);
    /// shown in the status line when it opens
    fn describe(&self) -> String;
}

/// opens the output the first time the editor needs it
pub type OpenOutput = Box<dyn Fn() -> Result<Box<dyn Output>, String>>;

/// told the project (as JSON) and the take's f0 whenever the edits change (a plug-in keeps them in the host's project)
pub type OnChange = Box<dyn FnMut(&str, &[f64])>;

/// What the editor opens
pub enum Source {
    /// a WAV file; the project is saved beside it (TAKE.wav.pe.json)
    File(String),
    /// audio handed over (a plug-in's take), with its f0 and project when known from before
    Audio { name: String, x: Vec<f64>, rate: u32, f0: Option<Vec<f64>>, project: Option<String> },
}

/// a project's notes, bumps and key from its JSON, for a take of `frames` frames
fn parse_project(text: &str, frames: usize) -> Option<(Vec<Note>, Vec<Bump>, Option<Scale>)> {
    let v = serde_json::from_str::<serde_json::Value>(text).ok()?;
    let num = |o: &serde_json::Value, k: &str| o[k].as_f64();
    let notes: Vec<Note> = v["notes"]
        .as_array()?
        .iter()
        .filter_map(|o| Some(Note { a: o["a"].as_u64()? as usize, b: o["b"].as_u64()? as usize, pitch: num(o, "pitch")?, shift: num(o, "shift")?, modulation: num(o, "mod")?, drift: num(o, "drift")?, gain: num(o, "gain")?, start: num(o, "start").unwrap_or(1.0), end: num(o, "end").unwrap_or(1.0) }))
        .collect();
    if notes.is_empty() || !notes.iter().all(|x| x.a < x.b && x.b <= frames) {
        return None;
    }
    let bumps = v["bumps"].as_array().map(|a| a.iter().filter_map(|o| Some(Bump { at: num(o, "at")?, sigma: num(o, "sigma")?, cents: num(o, "cents")? })).collect()).unwrap_or_default();
    Some((notes, bumps, v["scale"].as_str().and_then(Scale::parse)))
}

/// a project as JSON
pub fn project_json(notes: &[Note], bumps: &[Bump], scale: Option<Scale>) -> String {
    let notes: Vec<String> = notes
        .iter()
        .map(|n| format!("{{\"a\":{},\"b\":{},\"pitch\":{},\"shift\":{},\"mod\":{},\"drift\":{},\"gain\":{},\"start\":{},\"end\":{}}}", n.a, n.b, n.pitch, n.shift, n.modulation, n.drift, n.gain, n.start, n.end))
        .collect();
    let bumps: Vec<String> = bumps.iter().map(|b| format!("{{\"at\":{},\"sigma\":{},\"cents\":{}}}", b.at, b.sigma, b.cents)).collect();
    let scale = scale.map_or("null".to_string(), |k| format!("\"{}\"", k.name()));
    format!("{{\"version\":1,\"scale\":{scale},\"notes\":[\n{}\n],\"bumps\":[{}]}}\n", notes.join(",\n"), bumps.join(","))
}

/// A take rendered with a saved project, without a window (a plug-in opening the host's project): None when the
/// project does not read or does not fit the take
pub fn render_project(x: &[f32], rate: u32, f0: &[f64], project: &str) -> Option<Vec<f32>> {
    let (notes, bumps, _) = parse_project(project, f0.len())?;
    let x: Vec<f64> = x.iter().map(|v| *v as f64).collect();
    let (out, _) = pitch_core::render::render(&x, rate, f0, &to_midi(f0), &notes, &bumps);
    Some(out.iter().map(|v| *v as f32).collect())
}
use pitch_core::*;
use std::collections::BTreeSet;
use std::sync::mpsc;

const BG: Color32 = Color32::from_rgb(0x0c, 0x0d, 0x10);
const PANEL: Color32 = Color32::from_rgb(0x15, 0x17, 0x1c);
const BLACK_KEY: Color32 = Color32::from_rgb(0x10, 0x12, 0x16);
const IN_KEY: Color32 = Color32::from_rgb(0x19, 0x1c, 0x23);
const IN_KEY_TONIC: Color32 = Color32::from_rgb(0x16, 0x24, 0x22);
const GRID: Color32 = Color32::from_rgb(0x22, 0x25, 0x2d);
const TEXT: Color32 = Color32::from_rgb(0xe6, 0xe8, 0xee);
const MUTED: Color32 = Color32::from_rgb(0x7d, 0x84, 0x94);
const ACCENT: Color32 = Color32::from_rgb(0x37, 0xd6, 0xa4);
const ORIG: Color32 = Color32::from_rgb(0xff, 0x6b, 0x6b);
const CORR: Color32 = Color32::from_rgb(0x4c, 0xc9, 0xf0);
const NOTE: Color32 = Color32::from_rgb(0x8b, 0x93, 0xa6);
const UP: Color32 = Color32::from_rgb(0x4c, 0xc9, 0xf0);
const DOWN: Color32 = Color32::from_rgb(0xff, 0xb4, 0x54);
const SEL: Color32 = Color32::from_rgb(0xff, 0xf2, 0x75);
const RULER: f32 = 22.0;
const KEYS: f32 = 46.0;

/// a tool's icon in `r`: pitch, a note with an arrow up and down; vibrato, a quick wave; drift, a slow one over a
/// straight line; volume, a widening wedge; split, scissors; bend, a bump on a line with its handle
fn tool_icon(p: &egui::Painter, r: Rect, tool: Tool, col: Color32) {
    let (c, s) = (r.center(), r.width().min(r.height()) / 2.0);
    let at = |x: f32, y: f32| Pos2::new(c.x + x * s, c.y + y * s);
    let st = Stroke::new(1.6, col);
    let curve = |f: &dyn Fn(f32) -> f32| -> Vec<Pos2> { (0..=24).map(|i| { let x = -1.0 + i as f32 / 12.0; at(x, f(x)) }).collect() };
    match tool {
        Tool::Pitch => {
            p.rect_filled(Rect::from_min_max(at(-1.0, -0.2), at(0.25, 0.2)), 2.0, col);
            p.line_segment([at(0.7, -0.95), at(0.7, 0.95)], st);
            for d in [-1.0f32, 1.0] {
                p.line_segment([at(0.7, 0.95 * d), at(0.4, 0.6 * d)], st);
                p.line_segment([at(0.7, 0.95 * d), at(1.0, 0.6 * d)], st);
            }
        }
        Tool::Vibrato => {
            p.add(egui::Shape::line(curve(&|x| 0.6 * (x * 2.5 * std::f32::consts::PI).sin()), st));
        }
        Tool::Drift => {
            p.line_segment([at(-1.0, 0.55), at(1.0, 0.55)], Stroke::new(1.0, col.gamma_multiply(0.5)));
            p.add(egui::Shape::line(curve(&|x| 0.3 - 0.75 * (std::f32::consts::FRAC_PI_2 * (x + 1.0)).sin()), st));
        }
        Tool::Gain => {
            p.add(egui::Shape::closed_line(vec![at(-1.0, 0.0), at(1.0, -0.7), at(1.0, 0.7)], st));
        }
        Tool::Scissors => {
            // scissors: two rings, two blades crossing
            for d in [-1.0f32, 1.0] {
                p.circle_stroke(at(-0.68, 0.5 * d), 0.3 * s, st);
                p.line_segment([at(-0.45, 0.32 * d), at(1.0, -0.42 * d)], st);
            }
        }
        Tool::Push => {
            p.add(egui::Shape::line(curve(&|x| 0.55 - 1.2 * (-x * x / 0.12).exp()), st));
            let h = at(0.0, -0.65);
            p.add(egui::Shape::convex_polygon(vec![h + Vec2::new(0.0, -3.5), h + Vec2::new(3.5, 0.0), h + Vec2::new(0.0, 3.5), h + Vec2::new(-3.5, 0.0)], col, Stroke::NONE));
        }
    }
}

/// the tools in their keys' order (their names in text.rs)
const TOOLS: [Tool; 6] = [Tool::Pitch, Tool::Vibrato, Tool::Drift, Tool::Gain, Tool::Scissors, Tool::Push];

/// what a drag changes on the notes: a tool's own, or the pitch tool's spots on a note (as Logic's Flex Pitch has
/// them: the start's and end's movement and the fine pitch above, the gain, the vibrato and the drift below)
#[derive(Clone, Copy, PartialEq, Debug)]
enum Param {
    Shift,
    Fine,
    Vibrato,
    Drift,
    Start,
    End,
    Gain,
}

/// the pitch tool's spots on a note: above, left to right; then below
const SPOTS: [Param; 6] = [Param::Start, Param::Fine, Param::End, Param::Gain, Param::Vibrato, Param::Drift];

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Pitch,
    Vibrato,
    Drift,
    Gain,
    Scissors,
    /// a soft push on the pitch where the mouse is (a Bump)
    Push,
}

struct Take {
    x: Vec<f64>,
    rate: u32,
    f0: Vec<f64>,
    midi: Vec<f64>,
    /// level per frame, dB under the take's loud parts
    env: Vec<f32>,
}

/// playing, from where it started (Enter goes back there)
struct Play {
    from: f64,
}

struct Drag {
    /// what it changes
    param: Param,
    y0: f32,
    before: Vec<Note>,
    start: Vec<(usize, f64)>,
    grabbed: usize,
    /// the semitone last auditioned for the grabbed note (a new one sounds as the drag reaches it)
    cued: i64,
}

/// a render the renderer finished: for edit `gen`, the changed samples (start, values)
struct Done {
    gen: u64,
    parts: Vec<(usize, Vec<f64>)>,
    redone: usize,
    ms: f64,
}

struct Renderer {
    tx: mpsc::Sender<(u64, Vec<Note>, Vec<Bump>)>,
    rx: mpsc::Receiver<Done>,
    /// the latest edit sent and the latest done
    gen: u64,
    done: u64,
}

impl Renderer {
    /// a thread with the take's render session: it takes the newest edit waiting (older ones are skipped), brings
    /// the render up to it and sends the changed samples back
    fn start(t: &Take, ctx: egui::Context) -> Renderer {
        let (tx, jobs) = mpsc::channel::<(u64, Vec<Note>, Vec<Bump>)>();
        let (done_tx, rx) = mpsc::channel();
        let mut s = render::Session::new(t.x.clone(), t.rate, t.f0.clone(), t.midi.clone());
        std::thread::spawn(move || {
            while let Ok(mut job) = jobs.recv() {
                while let Ok(newer) = jobs.try_recv() {
                    job = newer;
                }
                let started = std::time::Instant::now();
                let (changed, redone) = s.update(&job.1, &job.2);
                let parts = changed.iter().map(|&(a, b)| (a, s.out[a..b].to_vec())).collect();
                if done_tx.send(Done { gen: job.0, parts, redone, ms: started.elapsed().as_secs_f64() * 1000.0 }).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Renderer { tx, rx, gen: 0, done: 0 }
    }
}

/// The undo and redo lists, kept by a host while the window is closed (only for the same edits it was taken from)
#[derive(Clone, Default)]
pub struct History {
    undo: Vec<(Vec<Note>, Vec<Bump>)>,
    redo: Vec<(Vec<Note>, Vec<Bump>)>,
}

impl History {
    pub fn is_empty(&self) -> bool {
        self.undo.is_empty() && self.redo.is_empty()
    }
}

pub struct App {
    name: String,
    take: Option<Take>,
    loading: Option<mpsc::Receiver<Result<Take, String>>>,
    notes: Vec<Note>,
    rendered: Vec<f64>,
    /// the renderer on its own thread: edits go to it, the changed audio comes back (playback goes on meanwhile)
    renderer: Option<Renderer>,
    sel: BTreeSet<usize>,
    tool: Tool,
    snap: bool,
    /// the key the snap and the arrows keep to, chosen by hand (None: every semitone)
    scale: Option<Scale>,
    /// middle C named C3 (Yamaha, Cubase) instead of C4; kept in the settings
    middle_c3: bool,
    /// the words' language (the settings, else the system's) and the typeface
    lang: Lang,
    face: Face,
    listen_take: bool,
    // the view: seconds at the left edge, px per second, MIDI at the top, px per semitone
    t0: f64,
    pps: f64,
    top: f64,
    ppn: f64,
    undo: Vec<(Vec<Note>, Vec<Bump>)>,
    redo: Vec<(Vec<Note>, Vec<Bump>)>,
    /// the output plays every finished render (not only while the editor plays): see live_output
    live: bool,
    bumps: Vec<Bump>,
    sel_bump: Option<usize>,
    /// the width new bumps get (frames; [ and ] change it, and the selected bump's)
    bump_sigma: f64,
    /// a bump being dragged: the bumps before, where the mouse went down, the bump's cents and place then, and
    /// whether it was made by this drag (then only its height follows the mouse)
    bump_drag: Option<(Vec<Bump>, Pos2, f64, f64, bool)>,
    /// a selection box being dragged from here
    box_from: Option<Pos2>,
    /// the take's path (the project is saved beside it) and whether there are unsaved edits
    path: String,
    dirty: bool,
    /// a project handed over with the audio, put in place once the take is analysed
    saved: Option<String>,
    on_change: Option<OnChange>,
    /// where the roll's note area was drawn last (the tests aim the mouse with it)
    area: Rect,
    playhead: f64,
    play: Option<Play>,
    /// the audio output, opened at the first play (none in the tests)
    player: Option<Box<dyn Output>>,
    open_output: OpenOutput,
    /// the last pitch auditioned (MIDI), and the note when it was the note itself (with its length in samples)
    cued: Option<f64>,
    cued_note: Option<(usize, usize)>,
    /// (tests) the last cue's sound
    #[cfg(test)]
    last_cue: Vec<f32>,
    /// the take and the render as the player reads them
    take32: std::sync::Arc<Vec<f32>>,
    rend32: std::sync::Arc<Vec<f32>>,
    drag: Option<Drag>,
    status: String,
    shot: Option<(String, u32)>,
}

/// `rect` filled with a horizontal gradient from `left` to `right`
fn gradient(p: &egui::Painter, rect: Rect, left: Color32, right: Color32) {
    let mut mesh = egui::Mesh::default();
    for (pos, col) in [(rect.left_top(), left), (rect.right_top(), right), (rect.right_bottom(), right), (rect.left_bottom(), left)] {
        mesh.colored_vertex(pos, col);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(mesh));
}

fn read_wav(path: &str) -> Result<(Vec<f64>, u32), String> {
    let mut r = hound::WavReader::open(path).map_err(|e| format!("{path}: {e}"))?;
    let spec = r.spec();
    let ch = spec.channels as usize;
    let all: Vec<f64> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().map(|s| s.unwrap_or(0.0) as f64).collect(),
        hound::SampleFormat::Int => {
            let k = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f64;
            r.samples::<i32>().map(|s| s.unwrap_or(0) as f64 * k).collect()
        }
    };
    Ok((all.chunks(ch).map(|c| c.iter().sum::<f64>() / ch as f64).collect(), spec.sample_rate))
}

/// this program's folder for the cache (f0 per take) or the settings: XDG on Linux, %LOCALAPPDATA% / %APPDATA% on
/// Windows
fn app_dir(cache: bool) -> std::path::PathBuf {
    let env = |k: &str| std::env::var_os(k).map(std::path::PathBuf::from);
    let home = || env("HOME").unwrap_or_default();
    let base = if cfg!(windows) {
        env(if cache { "LOCALAPPDATA" } else { "APPDATA" }).unwrap_or_default()
    } else if cache {
        env("XDG_CACHE_HOME").unwrap_or_else(|| home().join(".cache"))
    } else {
        env("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config"))
    };
    base.join("kotone")
}

/// a note's name with its octave: middle C (MIDI 60) is C4, or C3 as Yamaha and Cubase write it
fn note_name(m: i64, c3: bool) -> String {
    const NAMES: [&str; 12] = ["C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B"];
    format!("{}{}", NAMES[m.rem_euclid(12) as usize], m.div_euclid(12) - if c3 { 2 } else { 1 })
}

/// The typefaces built in (app/fonts, both unmodified under the SIL Open Font License; user 2026-12-01: both, chosen in
/// the settings with the language)
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Face {
    /// Source Han Sans TW (思源黑體): plain, clear when small
    Sans,
    /// jf open huninn (粉圓): rounded
    Rounded,
}

static SOURCE_HAN_SANS: &[u8] = include_bytes!("../fonts/SourceHanSansTW-Regular.otf");
static OPEN_HUNINN: &[u8] = include_bytes!("../fonts/jf-openhuninn-2.1.ttf");

impl Face {
    pub fn code(self) -> &'static str {
        match self {
            Face::Sans => "sans",
            Face::Rounded => "rounded",
        }
    }
}

/// The settings kept between runs (not the project's)
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    /// middle C named C3
    pub c3: bool,
    /// the words' language (the system's when not chosen)
    pub lang: Lang,
    pub face: Face,
}

pub fn settings() -> Settings {
    let v = std::fs::read_to_string(settings_file()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).unwrap_or_default();
    Settings {
        c3: v["middle_c"].as_str() == Some("C3"),
        lang: v["lang"].as_str().and_then(Lang::from_code).unwrap_or_else(Lang::system),
        face: if v["font"].as_str() == Some("rounded") { Face::Rounded } else { Face::Sans },
    }
}

fn save_settings(s: Settings) {
    let f = settings_file();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&f, format!("{{\"middle_c\":\"{}\",\"lang\":\"{}\",\"font\":\"{}\"}}\n", if s.c3 { "C3" } else { "C4" }, s.lang.code(), s.face.code()));
}

/// The chosen typeface first for the words (and after egui's own monospace for the numbers), the system's Chinese font
/// and symbols after it for anything it lacks
pub fn install_fonts(ctx: &egui::Context, face: Face) {
    let mut fonts = egui::FontDefinitions::default();
    let bytes = match face {
        Face::Sans => SOURCE_HAN_SANS,
        Face::Rounded => OPEN_HUNINN,
    };
    fonts.font_data.insert("face".into(), egui::FontData::from_static(bytes).into());
    fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "face".into());
    fonts.families.entry(egui::FontFamily::Monospace).or_default().push("face".into());
    let mut fallback = |name: &str, path: &str, index: u32| {
        if let Ok(b) = std::fs::read(path) {
            let mut data = egui::FontData::from_owned(b);
            data.index = index;
            fonts.font_data.insert(name.into(), data.into());
            for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(fam).or_default().push(name.into());
            }
            true
        } else {
            false
        }
    };
    for (p, index) in [("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 3), ("/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc", 3), ("C:\\Windows\\Fonts\\msjh.ttc", 0)] {
        if fallback("cjk", p, index) {
            break;
        }
    }
    // symbols where neither has them (Windows); the play button is drawn
    fallback("symbols", "C:\\Windows\\Fonts\\seguisym.ttf", 0);
    ctx.set_fonts(fonts);
}

/// the settings kept between runs (not the project's): where they are written, unless PE_SETTINGS says
fn settings_file() -> std::path::PathBuf {
    std::env::var_os("PE_SETTINGS").map(std::path::PathBuf::from).unwrap_or_else(|| app_dir(false).join("settings.json"))
}

/// the take read and analysed (the f0 from the cache when this take was analysed before)
fn load(path: String, models: String) -> Result<Take, String> {
    let (x, rate) = read_wav(&path)?;
    let stem = std::path::Path::new(&path).file_stem().unwrap_or_default().to_string_lossy().into_owned();
    analyse(&stem, x, rate, &models, None)
}

/// how much of a note is heard when it is auditioned (seconds)
const CUE_NOTE: f64 = 1.5;

/// `x` at rate `from` read at rate `to` (linear between samples; for the cues)
pub fn resample(x: &[f32], from: f64, to: f64) -> Vec<f32> {
    if (from - to).abs() < 1e-9 || x.len() < 2 {
        return x.to_vec();
    }
    let n = ((x.len() - 1) as f64 * to / from).floor() as usize + 1;
    (0..n)
        .map(|j| {
            let p = j as f64 * from / to;
            let i = (p.floor() as usize).min(x.len() - 2);
            let f = (p - i as f64) as f32;
            x[i] + (x[i + 1] - x[i]) * f
        })
        .collect()
}

/// the cue: 0.35 s of a soft tone (a few harmonics, falling off), a 5 ms rise, an exponential fall, the last 20 ms
/// faded to nothing; peak about -14 dBFS
pub fn tone(midi: f64, rate: f64) -> Vec<f32> {
    let hz = 440.0 * 2f64.powf((midi - 69.0) / 12.0);
    let n = (0.35 * rate) as usize;
    let (rise, fall) = (0.005 * rate, 0.02 * rate);
    (0..n)
        .map(|i| {
            let t = i as f64 / rate;
            let ph = 2.0 * std::f64::consts::PI * hz * t;
            let v = ph.sin() + 0.35 * (2.0 * ph).sin() + 0.12 * (3.0 * ph).sin();
            let env = (i as f64 / rise).min(1.0) * (-t * 6.0).exp() * ((n - i) as f64 / fall).min(1.0);
            (0.2 * v / 1.47 * env) as f32
        })
        .collect()
}

/// the f0 cache's file for a take: its name, length and rate, and a hash of a sample of it (two captures of the same
/// length are told apart)
fn cache_name(name: &str, x: &[f64], rate: u32) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for v in x.iter().step_by(97) {
        h = (h ^ (*v as f32).to_bits() as u64).wrapping_mul(0x100000001b3);
    }
    format!("{}-{}-{rate}-{h:016x}.f64", name.replace([' ', '/', '\\'], "_"), x.len())
}

/// a take's f0 (given, or from the cache, or tracked now and cached), notes' pitch and level
fn analyse(name: &str, x: Vec<f64>, rate: u32, models: &str, f0: Option<Vec<f64>>) -> Result<Take, String> {
    let cache = std::env::var_os("PE_CACHE").map(std::path::PathBuf::from).unwrap_or_else(|| app_dir(true));
    let _ = std::fs::create_dir_all(&cache);
    let file = cache.join(cache_name(name, &x, rate));
    let read = || std::fs::read(&file).ok().map(|b| b.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect::<Vec<f64>>());
    let f0: Vec<f64> = match f0.filter(|f| !f.is_empty()).or_else(read) {
        Some(f) => f,
        None => {
            let tr = pitch_track::Tracker::load(std::path::Path::new(models), 4)?;
            let mono: Vec<f32> = x.iter().map(|v| *v as f32).collect();
            let f = tr.f0(&mono, rate)?;
            let _ = std::fs::write(&file, f.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
            f
        }
    };
    let k = frame_sample(1, rate);
    let mut env: Vec<f32> = (0..f0.len())
        .map(|i| {
            let s = &x[(i * k).min(x.len())..((i + 1) * k).min(x.len())];
            (10.0 * (s.iter().map(|v| v * v).sum::<f64>() / s.len().max(1) as f64 + 1e-14).log10()) as f32
        })
        .collect();
    let mut sorted = env.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let loud = sorted[(sorted.len() as f64 * 0.995) as usize % sorted.len().max(1)];
    env.iter_mut().for_each(|v| *v -= loud);
    let midi = to_midi(&f0);
    Ok(Take { x, rate, f0, midi, env })
}

impl App {
    pub fn new(ctx: &egui::Context, source: Source, models: String, open_output: OpenOutput, on_change: Option<OnChange>) -> App {
        install_fonts(ctx, settings().face);
        let mut v = egui::Visuals::dark();
        v.panel_fill = PANEL;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = ACCENT.gamma_multiply(0.25);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        ctx.set_visuals(v);
        let (tx, rx) = mpsc::channel();
        let (path, name, saved) = match &source {
            Source::File(p) => (p.clone(), std::path::Path::new(p).file_name().unwrap_or_default().to_string_lossy().into_owned(), None),
            Source::Audio { name, project, .. } => (String::new(), name.clone(), project.clone()),
        };
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(match source {
                Source::File(p) => load(p, models),
                Source::Audio { name, x, rate, f0, .. } => analyse(&name, x, rate, &models, f0),
            });
            ctx.request_repaint();
        });
        App {
            saved,
            on_change,
            name,
            take: None,
            loading: Some(rx),
            notes: Vec::new(),
            rendered: Vec::new(),
            renderer: None,
            sel: BTreeSet::new(),
            tool: Tool::Pitch,
            snap: true,
            scale: None,
            middle_c3: settings().c3,
            lang: settings().lang,
            face: settings().face,
            listen_take: false,
            t0: 0.0,
            pps: 160.0,
            top: 80.0,
            ppn: 18.0,
            undo: Vec::new(),
            redo: Vec::new(),
            live: false,
            bumps: Vec::new(),
            sel_bump: None,
            bump_sigma: 8.0,
            bump_drag: None,
            box_from: None,
            path: path.clone(),
            dirty: false,
            area: Rect::NOTHING,
            playhead: 0.0,
            play: None,
            player: None,
            open_output,
            cued: None,
            cued_note: None,
            #[cfg(test)]
            last_cue: Vec::new(),
            take32: Default::default(),
            rend32: Default::default(),
            drag: None,
            status: settings().lang.text().analyzing.into(),
            shot: std::env::var("PE_SHOT").ok().map(|p| (p, 0)),
        }
    }

    /// the notes and bumps to the renderer (it works on the latest it has; playback keeps the last render meanwhile)
    fn render(&mut self) {
        self.report();
        if let Some(r) = &mut self.renderer {
            r.gen += 1;
            let _ = r.tx.send((r.gen, self.notes.clone(), self.bumps.clone()));
            self.status = self.t().processing.into();
        }
    }

    /// what the renderer sent back since the last frame, applied; `block`: wait until it has done the latest edit
    fn take_renders(&mut self, block: bool) {
        loop {
            let Some(r) = &mut self.renderer else { return };
            if r.done == r.gen {
                return;
            }
            let got = if block { r.rx.recv().ok() } else { r.rx.try_recv().ok() };
            let Some(Done { gen, parts, redone, ms }) = got else { return };
            r.done = gen;
            let mut f32s = (*self.rend32).clone();
            for (at, v) in parts {
                self.rendered[at..at + v.len()].copy_from_slice(&v);
                for (o, s) in f32s[at..at + v.len()].iter_mut().zip(&v) {
                    *o = *s as f32;
                }
            }
            self.rend32 = std::sync::Arc::new(f32s);
            let finished = gen == r.gen;
            if finished {
                // done: nothing to say (how many stretches and how long: the log's, not the user's)
                let _ = (redone, ms);
                self.status.clear();
            }
            // an output that plays the render wherever the host plays it (a DAW's ARA): every finished render to it
            if finished && self.live && self.play.is_none() && self.open_player() {
                if let Some(p) = &self.player {
                    p.swap(self.rend32.clone());
                }
            }
            // playing on, with the new render from the same place
            if let (Some(_), Some(p), false) = (&self.play, &self.player, self.listen_take) {
                p.swap(self.rend32.clone());
            }
        }
    }

    /// the notes changed from `before`: onto the undo list, rendered
    fn commit(&mut self, before: Vec<Note>) {
        if before == self.notes {
            return;
        }
        self.dirty = true;
        self.undo.push((before, self.bumps.clone()));
        if self.undo.len() > 500 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.render();
    }

    /// the bumps changed from `before`
    fn commit_bumps(&mut self, before: Vec<Bump>) {
        if before == self.bumps {
            return;
        }
        self.dirty = true;
        self.undo.push((self.notes.clone(), before));
        self.redo.clear();
        self.render();
    }

    fn project_file(&self) -> String {
        format!("{}.pe.json", self.path)
    }

    /// the notes and bumps as JSON beside the take (TAKE.wav.pe.json); a plug-in's take is kept by the host
    fn save(&mut self) {
        if self.path.is_empty() {
            return;
        }
        match std::fs::write(self.project_file(), project_json(&self.notes, &self.bumps, self.scale)) {
            Ok(()) => {
                self.dirty = false;
                self.status = self.t().saved.into();
            }
            Err(e) => self.status = fill(self.t().save_failed, &[&e]),
        }
    }

    /// a project put in place, if it reads and fits the take
    fn apply_project(&mut self, text: &str) -> bool {
        let frames = self.take.as_ref().map_or(0, |t| t.f0.len());
        match parse_project(text, frames) {
            Some((notes, bumps, scale)) => {
                (self.notes, self.bumps, self.scale) = (notes, bumps, scale);
                true
            }
            None => false,
        }
    }

    /// the saved project (beside the file, or handed over with the audio), if there is one and it reads
    fn load_project(&mut self) -> bool {
        match self.saved.take() {
            Some(text) => self.apply_project(&text),
            None if !self.path.is_empty() => std::fs::read_to_string(self.project_file()).is_ok_and(|t| self.apply_project(&t)),
            None => false,
        }
    }

    /// the edits changed: the hook told
    fn report(&mut self) {
        if let (Some(h), Some(t)) = (&mut self.on_change, &self.take) {
            h(&project_json(&self.notes, &self.bumps, self.scale), &t.f0);
        }
    }

    /// the render as a 24-bit WAV at the take's rate, beside the take (TAKE_edited.wav)
    fn export(&mut self) {
        if self.path.is_empty() {
            return;
        }
        self.take_renders(true);
        let Some(t) = &self.take else { return };
        let out = format!("{}_edited.wav", self.path.trim_end_matches(".wav").trim_end_matches(".WAV"));
        let spec = hound::WavSpec { channels: 1, sample_rate: t.rate, bits_per_sample: 24, sample_format: hound::SampleFormat::Int };
        let res = hound::WavWriter::create(&out, spec).and_then(|mut w| {
            for v in &self.rendered {
                w.write_sample((v.clamp(-1.0, 1.0) * 8388607.0).round() as i32)?;
            }
            w.finalize()
        });
        self.status = match res {
            Ok(()) => fill(self.t().exported, &[&out]),
            Err(e) => fill(self.t().export_failed, &[&e]),
        };
    }

    fn now(&self) -> f64 {
        match (&self.play, &self.player) {
            (Some(_), Some(p)) => p.state().1,
            _ => self.playhead,
        }
    }

    fn stop(&mut self) {
        if let Some(p) = &self.player {
            p.stop();
        }
        self.play = None;
    }

    /// the output device, opened the first time it is needed
    fn open_player(&mut self) -> bool {
        if self.player.is_none() {
            match (self.open_output)() {
                Ok(p) => {
                    self.status = fill(self.t().output, &[&p.describe()]);
                    self.player = Some(p);
                }
                Err(e) => {
                    self.status = fill(self.t().cant_play, &[&e]);
                    return false;
                }
            }
        }
        true
    }

    /// a short tone at this pitch (MIDI), over the playback if any (the tests only note it)
    fn cue(&mut self, m: f64) {
        self.cued = Some(m);
        self.cued_note = None;
        self.sound(tone(m, 48000.0), 48000);
    }

    /// note `i` as it sounds with the edits as they are now (its first CUE_NOTE seconds), over the playback if any:
    /// pressed, and at each semitone it is dragged to. Only that note goes through PSOLA (a few milliseconds), apart
    /// from the renderer, so it is heard at once.
    fn cue_note(&mut self, i: usize) {
        let Some(t) = &self.take else { return };
        let n = &self.notes[i];
        let (rate, len) = (t.rate, t.x.len());
        let s0 = frame_sample(n.a, rate).min(len);
        let s1 = frame_sample(n.b, rate).min(len).min(s0 + (CUE_NOTE * rate as f64) as usize);
        if s1 < s0 + 64 {
            return;
        }
        let off = offsets_with(&self.notes, &self.bumps, &t.midi);
        let mut y = if off[n.a.min(off.len() - 1)..n.b.min(off.len())].iter().any(|c| *c != 0.0) {
            psola::shift(&t.x, rate, &t.f0, &off, s0, s1)
        } else {
            t.x[s0..s1].to_vec()
        };
        // the note's gain, a 5 ms rise and a 30 ms fall
        let g = 10f64.powf(n.gain / 20.0);
        let (rise, fall, m) = (0.005 * rate as f64, 0.03 * rate as f64, y.len());
        for (k, v) in y.iter_mut().enumerate() {
            *v *= g * (k as f64 / rise).min(1.0) * ((m - k) as f64 / fall).min(1.0);
        }
        self.cued = Some(n.pitch + n.shift / 100.0);
        self.cued_note = Some((i, m));
        self.sound(y.into_iter().map(|v| v as f32).collect(), rate);
    }

    /// a cue to the output (the tests only note it)
    fn sound(&mut self, s: Vec<f32>, rate: u32) {
        #[cfg(test)]
        {
            self.last_cue = s.clone();
        }
        if !cfg!(test) && self.open_player() {
            self.player.as_ref().unwrap().cue(Arc::new(s), rate);
        }
    }

    /// play from `from` seconds (the take or the render, as B says)
    fn start(&mut self, from: f64) {
        let Some(t) = &self.take else { return };
        let rate = t.rate;
        if !self.open_player() {
            return;
        }
        let buf = if self.listen_take { self.take32.clone() } else { self.rend32.clone() };
        self.player.as_ref().unwrap().play(buf, rate, from);
        self.play = Some(Play { from });
    }

    fn note_at(&self, t: f64, m: f64) -> Option<usize> {
        self.notes.iter().position(|n| t >= n.a as f64 * HOP && t <= n.b as f64 * HOP && (m - (n.pitch + n.shift / 100.0)).abs() <= 0.45)
    }

    /// what the tool's drag changes
    fn param(tool: Tool) -> Param {
        match tool {
            Tool::Pitch | Tool::Scissors | Tool::Push => Param::Shift,
            Tool::Vibrato => Param::Vibrato,
            Tool::Drift => Param::Drift,
            Tool::Gain => Param::Gain,
        }
    }

    fn value(n: &Note, p: Param) -> f64 {
        match p {
            Param::Shift | Param::Fine => n.shift,
            Param::Vibrato => n.modulation,
            Param::Drift => n.drift,
            Param::Start => n.start,
            Param::End => n.end,
            Param::Gain => n.gain,
        }
    }

    fn set(n: &mut Note, p: Param, v: f64) {
        let factor = |v: f64| (v.clamp(0.0, 3.0) * 100.0).round() / 100.0;
        match p {
            Param::Shift | Param::Fine => n.shift = (v * 10.0).round() / 10.0,
            Param::Vibrato => n.modulation = factor(v),
            Param::Drift => n.drift = factor(v),
            Param::Start => n.start = factor(v),
            Param::End => n.end = factor(v),
            Param::Gain => n.gain = (v.clamp(-24.0, 12.0) * 2.0).round() / 2.0,
        }
    }

    /// a double click on a spot or with a tool: the gain to 0 dB; the fine pitch to the nearest semitone; the
    /// others to flat, or back to as sung when flat already
    fn reset(n: &mut Note, p: Param) {
        let to = match p {
            Param::Gain => 0.0,
            Param::Shift | Param::Fine => ((n.pitch + n.shift / 100.0).round() - n.pitch) * 100.0,
            _ if App::value(n, p) == 0.0 => 1.0,
            _ => 0.0,
        };
        App::set(n, p, to);
    }

    /// the selected notes cut (each at `at` when it is inside, else where cut_point says) and both parts selected
    fn split(&mut self, at: Option<usize>) {
        let Some(t) = &self.take else { return };
        let before = self.notes.clone();
        let mut out = Vec::new();
        let mut sel = BTreeSet::new();
        for (i, n) in self.notes.iter().enumerate() {
            let cut = if self.sel.contains(&i) { at.filter(|f| *f > n.a && *f < n.b).or_else(|| cut_point(&t.midi, n)) } else { None };
            match cut.and_then(|f| split_note(&t.midi, n, f)) {
                Some((a, b)) => {
                    sel.insert(out.len());
                    sel.insert(out.len() + 1);
                    out.push(a);
                    out.push(b);
                }
                None => {
                    if self.sel.contains(&i) {
                        sel.insert(out.len());
                    }
                    out.push(n.clone());
                }
            }
        }
        self.notes = out;
        self.sel = sel;
        self.commit(before);
    }

    /// the selected notes joined where they touch (a single selected note: with the next one)
    fn merge(&mut self) {
        let Some(t) = &self.take else { return };
        let before = self.notes.clone();
        let mut out: Vec<Note> = Vec::new();
        let mut sel = BTreeSet::new();
        let mut join = false;
        for (i, n) in self.notes.iter().enumerate() {
            let merged = if join { out.last().and_then(|l| merge_notes(&t.midi, l, n)) } else { None };
            match merged {
                Some(m) => {
                    *out.last_mut().unwrap() = m;
                }
                None => out.push(n.clone()),
            }
            if self.sel.contains(&i) {
                sel.insert(out.len() - 1);
            }
            // one note selected: with the next; several: the selected ones with each other
            join = self.sel.contains(&i) && (self.sel.len() == 1 || self.sel.contains(&(i + 1)));
        }
        self.notes = out;
        self.sel = sel;
        self.commit(before);
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let (mut pressed, mods) = (Vec::new(), ctx.input(|i| i.modifiers));
        ctx.input(|i| {
            for k in [Key::Space, Key::Enter, Key::B, Key::R, Key::S, Key::E, Key::X, Key::J, Key::Z, Key::Y, Key::A, Key::Escape, Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num0, Key::Delete, Key::Backspace, Key::OpenBracket, Key::CloseBracket, Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight, Key::Home, Key::End] {
                if i.key_pressed(k) {
                    pressed.push(k);
                }
            }
        });
        for k in pressed {
            match k {
                Key::Space => {
                    if self.play.is_some() {
                        self.playhead = self.now();
                        self.stop();
                    } else {
                        self.start(self.playhead);
                    }
                }
                Key::Enter => {
                    if let Some(p) = &self.play {
                        self.playhead = p.from;
                    }
                    self.stop();
                }
                Key::B => {
                    self.listen_take = !self.listen_take;
                    if self.play.is_some() {
                        let at = self.now();
                        self.start(at);
                    }
                }
                Key::S if mods.command => self.save(),
                Key::E if mods.command => self.export(),
                Key::Num1 => self.tool = Tool::Pitch,
                Key::Num2 => self.tool = Tool::Vibrato,
                Key::Num3 => self.tool = Tool::Drift,
                Key::Num4 => self.tool = Tool::Gain,
                Key::Num5 => self.tool = Tool::Scissors,
                Key::Num6 => self.tool = Tool::Push,
                Key::Delete | Key::Backspace | Key::R if self.sel_bump.is_some() => {
                    let before = self.bumps.clone();
                    self.bumps.remove(self.sel_bump.take().unwrap());
                    self.commit_bumps(before);
                }
                Key::OpenBracket | Key::CloseBracket => {
                    let k2 = if k == Key::CloseBracket { 1.25 } else { 0.8 };
                    self.bump_sigma = (self.bump_sigma * k2).clamp(2.0, 80.0);
                    if let Some(i) = self.sel_bump {
                        let before = self.bumps.clone();
                        self.bumps[i].sigma = (self.bumps[i].sigma * k2).clamp(2.0, 80.0);
                        self.bump_sigma = self.bumps[i].sigma;
                        self.commit_bumps(before);
                    }
                }
                Key::Num0 if mods.command => {
                    let all = mods.shift || self.sel.is_empty();
                    let chosen: Vec<usize> = if all { (0..self.notes.len()).collect() } else { self.sel.iter().copied().collect() };
                    self.fit(&chosen);
                }
                Key::Escape => self.sel.clear(),
                Key::A if mods.command => self.sel = (0..self.notes.len()).collect(),
                Key::Z if mods.command && mods.shift => self.redo_step(),
                Key::Y if mods.command => self.redo_step(),
                Key::Z if mods.command => self.undo_step(),
                Key::R if !self.sel.is_empty() => {
                    let before = self.notes.clone();
                    for i in self.sel.clone() {
                        let n = &mut self.notes[i];
                        (n.shift, n.modulation, n.drift, n.gain, n.start, n.end) = (0.0, 1.0, 1.0, 0.0, 1.0, 1.0);
                    }
                    self.commit(before);
                }
                Key::X if !self.sel.is_empty() => {
                    let at = mods.shift.then(|| (self.now() / HOP) as usize);
                    self.split(at);
                }
                Key::J if !self.sel.is_empty() => self.merge(),
                Key::ArrowUp | Key::ArrowDown if !self.sel.is_empty() => {
                    let before = self.notes.clone();
                    let dir = if k == Key::ArrowUp { 1.0 } else { -1.0 };
                    for i in self.sel.clone() {
                        let n = &mut self.notes[i];
                        // Ctrl+Shift: 1 cent (as OpenTune); Alt: 5 cents; else to the next semitone
                        let fine = if mods.command && mods.shift { Some(1.0) } else if mods.alt { Some(5.0) } else { None };
                        if let Some(step) = fine {
                            n.shift = ((n.shift + step * dir) * 10.0).round() / 10.0;
                        } else {
                            let m = n.pitch + n.shift / 100.0;
                            let target = match self.scale {
                                Some(k) => k.step(m, dir as i64),
                                None if dir > 0.0 => (m + 1e-6).floor() + 1.0,
                                None => (m - 1e-6).ceil() - 1.0,
                            };
                            n.shift = ((target - n.pitch) * 1000.0).round() / 10.0;
                        }
                    }
                    self.commit(before);
                }
                Key::ArrowLeft | Key::ArrowRight if !self.notes.is_empty() => {
                    let cur = self.sel.iter().next_back().copied();
                    let i = match (cur, k == Key::ArrowRight) {
                        (Some(c), true) => (c + 1).min(self.notes.len() - 1),
                        (Some(c), false) => c.saturating_sub(1),
                        (None, _) => self.notes.iter().position(|n| n.a as f64 * HOP >= self.playhead).unwrap_or(0),
                    };
                    if !mods.shift {
                        self.sel.clear();
                    }
                    self.sel.insert(i);
                    self.show(i);
                }
                Key::Home | Key::End if !self.notes.is_empty() => {
                    // the first / last note (Shift: added to the selection)
                    let i = if k == Key::Home { 0 } else { self.notes.len() - 1 };
                    if !mods.shift {
                        self.sel.clear();
                    }
                    self.sel.insert(i);
                    self.show(i);
                }
                _ => {}
            }
        }
    }

    /// the view moved (no zoom) so that this note is in sight: left of it, half a second before; right of it, ending
    /// half a second before the edge
    fn show(&mut self, i: usize) {
        let n = &self.notes[i];
        let (a, b) = (n.a as f64 * HOP, n.b as f64 * HOP);
        let w = (self.area.width() as f64 / self.pps).max(1.0);
        if a < self.t0 {
            self.t0 = (a - 0.5).max(0.0);
        } else if b > self.t0 + w {
            self.t0 = (b + 0.5 - w).min(a - 0.5).max(0.0);
        }
    }

    /// the view on these notes: their time across the roll with a margin each side, their pitch (as moved, and the
    /// take's) with two semitones above and below (Ctrl+0 the selection, Ctrl+Shift+0 all)
    fn fit(&mut self, chosen: &[usize]) {
        let ns: Vec<&Note> = chosen.iter().filter_map(|&i| self.notes.get(i)).collect();
        if ns.is_empty() || self.area.width() <= 0.0 || self.area.height() <= 0.0 {
            return;
        }
        let (a, b) = (ns.iter().map(|n| n.a).min().unwrap() as f64 * HOP, ns.iter().map(|n| n.b).max().unwrap() as f64 * HOP);
        let (lo, hi) = ns.iter().fold((f64::MAX, f64::MIN), |(l, h), n| {
            let m = n.pitch + n.shift / 100.0;
            (l.min(m).min(n.pitch), h.max(m).max(n.pitch))
        });
        let (w, h) = (self.area.width() as f64, self.area.height() as f64);
        let span = (b - a).max(0.05);
        self.pps = (w / (span * 1.1)).clamp(5.0, 2000.0);
        self.t0 = ((a + b) / 2.0 - w / self.pps / 2.0).max(0.0);
        self.ppn = (h / (hi - lo + 4.0)).clamp(4.0, 60.0);
        self.top = (hi + lo) / 2.0 + h / self.ppn / 2.0;
    }

    /// the output plays the render wherever its host plays (a DAW's ARA): each finished render is handed to it, not
    /// only while the editor plays
    pub fn live_output(&mut self) {
        self.live = true;
    }

    /// waits for the render of the latest edit and hands it over (a window about to close keeps no edit unheard)
    pub fn finish_renders(&mut self) {
        self.take_renders(true);
    }

    /// an edit from outside the window (a project's notes and bumps), made as the user would: undoable, rendered,
    /// reported; false while the take is not ready or the project does not read
    pub fn edit(&mut self, project: &str) -> bool {
        if self.take.is_none() {
            return false;
        }
        let (notes, bumps) = (self.notes.clone(), self.bumps.clone());
        if !self.apply_project(project) {
            return false;
        }
        self.dirty = true;
        self.undo.push((notes, bumps));
        self.redo.clear();
        self.render();
        true
    }

    /// one step undone, as by the undo button; false: nothing to undo (or the take is not ready)
    pub fn undo(&mut self) -> bool {
        if self.take.is_none() || self.undo.is_empty() {
            return false;
        }
        self.undo_step();
        true
    }

    /// the undo and redo lists, to be handed back with set_history when the same edits are opened again
    pub fn history(&self) -> History {
        History { undo: self.undo.clone(), redo: self.redo.clone() }
    }

    pub fn set_history(&mut self, h: History) {
        (self.undo, self.redo) = (h.undo, h.redo);
    }

    fn undo_step(&mut self) {
        if let Some((n, b)) = self.undo.pop() {
            self.redo.push((std::mem::replace(&mut self.notes, n), std::mem::replace(&mut self.bumps, b)));
            self.sel.clear();
            self.sel_bump = None;
            self.render();
        }
    }

    fn save_settings(&self) {
        save_settings(Settings { c3: self.middle_c3, lang: self.lang, face: self.face });
    }

    /// the words in the chosen language
    fn t(&self) -> &'static Text {
        self.lang.text()
    }

    fn redo_step(&mut self) {
        if let Some((n, b)) = self.redo.pop() {
            self.undo.push((std::mem::replace(&mut self.notes, n), std::mem::replace(&mut self.bumps, b)));
            self.sel.clear();
            self.sel_bump = None;
            self.render();
        }
    }

    fn roll(&mut self, ui: &mut egui::Ui) {
        let (resp, p) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        // the right button: the tools, and the view
        resp.context_menu(|ui| {
            let t = self.t();
            for (k, tool) in TOOLS.into_iter().enumerate() {
                if ui.selectable_label(self.tool == tool, t.tools[k]).clicked() {
                    self.tool = tool;
                    ui.close();
                }
            }
            ui.separator();
            if ui.add(egui::Button::new(t.zoom_selection).shortcut_text("Ctrl+0")).clicked() {
                let chosen: Vec<usize> = if self.sel.is_empty() { (0..self.notes.len()).collect() } else { self.sel.iter().copied().collect() };
                self.fit(&chosen);
                ui.close();
            }
            if ui.add(egui::Button::new(t.zoom_all).shortcut_text("Ctrl+Shift+0")).clicked() {
                self.fit(&(0..self.notes.len()).collect::<Vec<_>>());
                ui.close();
            }
            ui.separator();
            if ui.selectable_label(self.middle_c3, t.middle_c3).clicked() {
                self.middle_c3 = !self.middle_c3;
                self.save_settings();
                ui.close();
            }
            if ui.button(t.other_language).clicked() {
                self.lang = if self.lang == Lang::Zh { Lang::En } else { Lang::Zh };
                self.save_settings();
                ui.close();
            }
            ui.separator();
            for (face, name) in [(Face::Sans, t.font_sans), (Face::Rounded, t.font_rounded)] {
                if ui.selectable_label(self.face == face, name).clicked() {
                    self.face = face;
                    install_fonts(ui.ctx(), face);
                    self.save_settings();
                    ui.close();
                }
            }
        });
        let r = resp.rect;
        p.rect_filled(r, 0.0, BG);
        let Some(t) = &self.take else {
            p.text(r.center(), egui::Align2::CENTER_CENTER, &self.status, egui::FontId::proportional(18.0), MUTED);
            return;
        };
        let area = Rect::from_min_max(Pos2::new(r.left() + KEYS, r.top() + RULER), r.max);
        self.area = area;
        let (t0, pps, top, ppn) = (self.t0, self.pps, self.top, self.ppn);
        let x_of = |f: f64| area.left() + ((f * HOP - t0) * pps) as f32;
        let y_of = |m: f64| area.top() + ((top - m) * ppn) as f32;
        let t_of = |x: f32| t0 + (x - area.left()) as f64 / pps;
        let m_of = |y: f32| top - (y - area.top()) as f64 / ppn;
        // lanes and keys
        let (m_lo, m_hi) = (m_of(r.bottom()).floor() as i64, top.ceil() as i64);
        for m in m_lo..=m_hi {
            let y = y_of(m as f64 + 0.5);
            let lane = Rect::from_min_size(Pos2::new(area.left(), y), Vec2::new(area.width(), ppn as f32));
            match self.scale {
                // a key chosen: its lanes lit, the tonic's a little green, the others left dark
                Some(k) if k.contains(m) => { p.rect_filled(lane, 0.0, if (m - k.root as i64).rem_euclid(12) == 0 { IN_KEY_TONIC } else { IN_KEY }); }
                Some(_) => {}
                None if [1, 3, 6, 8, 10].contains(&m.rem_euclid(12)) => { p.rect_filled(lane, 0.0, BLACK_KEY); }
                None => {}
            }
            p.line_segment([Pos2::new(area.left(), y), Pos2::new(r.right(), y)], Stroke::new(if m.rem_euclid(12) == 11 { 1.0 } else { 0.5 }, GRID));
        }
        // the keyboard: one lane per semitone (the roll's rows), so the white keys are as wide as the lanes they cover:
        // their own and half of a black neighbour's; the black keys 60 % long on their lanes; the keys of the
        // selected notes lit
        let keys = Rect::from_min_max(Pos2::new(r.left(), area.top()), Pos2::new(area.left(), r.bottom()));
        let kp = p.with_clip_rect(keys);
        let black = |m: i64| [1, 3, 6, 8, 10].contains(&m.rem_euclid(12));
        let lit: std::collections::HashSet<i64> = self.sel.iter().filter_map(|i| self.notes.get(*i)).map(|n| (n.pitch + n.shift / 100.0).round() as i64).collect();
        // the keys lie with their fronts towards the roll: lit from above, so each white key is darker at its back
        // (the left), bright towards its front, with a rounded front edge and a hairline gap to the next key
        for m in m_lo..=m_hi {
            if black(m) {
                continue;
            }
            let up = if black(m + 1) { y_of(m as f64 + 1.0) } else { y_of(m as f64 + 0.5) };
            let down = if black(m - 1) { y_of(m as f64 - 1.0) } else { y_of(m as f64 - 0.5) };
            let key = Rect::from_min_max(Pos2::new(keys.left(), up + 0.5), Pos2::new(keys.right() - 1.0, down - 0.5));
            let (back, front) = if lit.contains(&m) {
                (Color32::from_rgb(0x2a, 0x9e, 0x7c), Color32::from_rgb(0x6c, 0xe8, 0xc0))
            } else {
                (Color32::from_rgb(0xa9, 0xae, 0xb8), Color32::from_rgb(0xec, 0xee, 0xf2))
            };
            gradient(&kp, key, back, front);
            // the front: a rounded lip, a little darker, and the key's lower edge in shade
            let lip = Rect::from_min_max(Pos2::new(key.right() - 3.0, key.top()), key.max);
            kp.rect_filled(lip, egui::CornerRadius { nw: 0, sw: 0, ne: 3, se: 3 }, front.gamma_multiply(0.86));
            kp.line_segment([Pos2::new(key.left(), key.bottom()), Pos2::new(key.right(), key.bottom())], Stroke::new(1.0, Color32::from_rgb(0x6e, 0x74, 0x80)));
            kp.line_segment([Pos2::new(key.left(), key.top()), Pos2::new(key.right() - 3.0, key.top())], Stroke::new(1.0, Color32::from_white_alpha(70)));
        }
        // the black keys: raised, so a soft shadow falls on the white keys below and in front; dark at the back,
        // a little lighter towards the front with a bevelled front cap and a highlight along the top edge
        for m in m_lo..=m_hi {
            if !black(m) {
                continue;
            }
            let rect = Rect::from_min_max(Pos2::new(keys.left(), y_of(m as f64 + 0.5) + 0.5), Pos2::new(keys.left() + keys.width() * 0.62, y_of(m as f64 - 0.5) - 0.5));
            for (k, alpha) in [(3.0, 30u8), (2.0, 45), (1.0, 60)] {
                kp.rect_filled(rect.translate(Vec2::new(k, k)), 2.0, Color32::from_black_alpha(alpha));
            }
            let (back, front) = if lit.contains(&m) {
                (Color32::from_rgb(0x12, 0x6b, 0x52), Color32::from_rgb(0x37, 0xd6, 0xa4))
            } else {
                (Color32::from_rgb(0x0b, 0x0c, 0x0f), Color32::from_rgb(0x34, 0x39, 0x43))
            };
            gradient(&kp, rect, back, front);
            let cap = Rect::from_min_max(Pos2::new(rect.right() - 4.0, rect.top()), rect.max);
            kp.rect_filled(cap, egui::CornerRadius { nw: 0, sw: 0, ne: 2, se: 2 }, front.gamma_multiply(1.25));
            kp.line_segment([Pos2::new(rect.left(), rect.top() + 0.5), Pos2::new(rect.right() - 4.0, rect.top() + 0.5)], Stroke::new(1.0, Color32::from_white_alpha(38)));
        }
        // the keybed's shade at the back
        gradient(&kp, Rect::from_min_max(keys.min, Pos2::new(keys.left() + 6.0, keys.bottom())), Color32::from_black_alpha(90), Color32::TRANSPARENT);
        kp.line_segment([Pos2::new(keys.right() - 0.5, keys.top()), Pos2::new(keys.right() - 0.5, keys.bottom())], Stroke::new(1.0, GRID));
        // the names with their octave (middle C, MIDI 60, is C4, or C3 when chosen): every white key when the lanes are tall enough, C
        // and F when less, only C when small
        for m in m_lo..=m_hi {
            let pc = m.rem_euclid(12);
            let show = if ppn >= 14.0 { !black(m) } else if ppn >= 7.0 { pc == 0 || pc == 5 } else { pc == 0 };
            if show {
                let col = if pc == 0 { Color32::from_rgb(0x15, 0x17, 0x1c) } else { Color32::from_rgb(0x4a, 0x50, 0x5c) };
                let size = if pc == 0 { 10.5 } else { 9.5 };
                kp.text(Pos2::new(keys.right() - 4.0, y_of(m as f64)), egui::Align2::RIGHT_CENTER, note_name(m, self.middle_c3), egui::FontId::monospace(size), col);
            }
        }
        // ruler
        p.rect_filled(Rect::from_min_max(r.min, Pos2::new(r.right(), area.top())), 0.0, PANEL);
        let step = if pps > 200.0 { 0.5 } else if pps > 60.0 { 1.0 } else if pps > 20.0 { 5.0 } else { 10.0 };
        let mut s = (t0 / step).ceil() * step;
        while x_of(s / HOP) < r.right() {
            let x = x_of(s / HOP);
            p.line_segment([Pos2::new(x, area.top()), Pos2::new(x, r.bottom())], Stroke::new(0.5, GRID));
            p.text(Pos2::new(x + 4.0, r.top() + RULER / 2.0), egui::Align2::LEFT_CENTER, format!("{}:{:04.1}", (s / 60.0) as u32, s % 60.0), egui::FontId::monospace(10.0), MUTED);
            s += step;
        }
        let clip = p.with_clip_rect(area);
        let (fa, fb) = (((t0 / HOP) as usize).min(t.f0.len()), ((t_of(r.right()) / HOP) as usize + 2).min(t.f0.len()));
        // the pitch tool's spots: on the note under the mouse (where the button went down while it is down: a drag
        // leaves the note before egui counts it as one), or the one whose spot is dragged, when it is wide enough
        let hover = ui.input(|i| if i.pointer.any_down() { i.pointer.press_origin() } else { i.pointer.hover_pos() });
        let spot_note = match &self.drag {
            Some(d) if d.param != Param::Shift => Some(d.grabbed),
            None if self.tool == Tool::Pitch => hover.and_then(|h| {
                self.notes.iter().position(|n| h.x >= x_of(n.a as f64) && h.x <= x_of(n.b as f64) && (h.y - y_of(n.pitch + n.shift / 100.0)).abs() <= 0.48 * ppn as f32 + 12.0)
            }),
            _ => None,
        };
        let spots: Vec<(Param, Pos2)> = match spot_note.map(|i| &self.notes[i]) {
            Some(n) if x_of(n.b as f64) - x_of(n.a as f64) >= 60.0 => {
                let (x0, x1, yc, dy) = (x_of(n.a as f64), x_of(n.b as f64), y_of(n.pitch + n.shift / 100.0), 0.48 * ppn as f32 + 6.0);
                let xs = [x0 + 10.0, (x0 + x1) / 2.0, x1 - 10.0];
                SPOTS.iter().enumerate().map(|(k, &q)| (q, Pos2::new(xs[k % 3], if k < 3 { yc - dy } else { yc + dy }))).collect()
            }
            _ => Vec::new(),
        };
        let spot_at = |c: Pos2| spots.iter().find(|s| s.1.distance(c) <= 8.0).map(|s| s.0);
        // the notes: contours as thick as the take is loud there
        for (i, n) in self.notes.iter().enumerate() {
            if n.b < fa || n.a > fb {
                continue;
            }
            let yc = y_of(n.pitch + n.shift / 100.0);
            let col = if n.shift > 0.0 { UP } else if n.shift < 0.0 { DOWN } else if n.pitch_edited() || n.gain != 0.0 { ACCENT } else { NOTE };
            let half = |f: usize| -> f32 {
                let (lo, hi) = (f.saturating_sub(1).max(n.a), (f + 2).min(n.b));
                let e = t.env[lo..hi].iter().sum::<f32>() / (hi - lo).max(1) as f32 + n.gain as f32;
                let v = ((e + 30.0) / 30.0).clamp(0.0, 1.0);
                ((0.1 + 0.9 * v * v) * 0.48 * ppn as f32).max(1.5)
            };
            let stepf = ((1.0 / (pps * HOP)) as usize).max(1);
            let frames: Vec<usize> = (n.a..n.b).step_by(stepf).chain([n.b - 1]).collect();
            let upper: Vec<Pos2> = frames.iter().map(|&f| Pos2::new(x_of(f as f64), yc - half(f))).collect();
            let lower: Vec<Pos2> = frames.iter().rev().map(|&f| Pos2::new(x_of(f as f64), yc + half(f))).collect();
            let mut pts = upper;
            pts.extend(lower);
            let selected = self.sel.contains(&i);
            let stroke = if selected { Stroke::new(2.0, SEL) } else { Stroke::new(1.3, col.gamma_multiply(if col == NOTE { 0.85 } else { 1.0 })) };
            clip.add(egui::Shape::closed_line(pts, stroke));
            clip.line_segment([Pos2::new(x_of(n.a as f64), yc), Pos2::new(x_of(n.b as f64), yc)], Stroke::new(0.5, col.gamma_multiply(0.35)));
        }
        // the pitch: the take's, and as edited
        let off = offsets_with(&self.notes, &self.bumps, &t.midi);
        for moved in [false, true] {
            let mut run: Vec<Pos2> = Vec::new();
            let flush = |run: &mut Vec<Pos2>| {
                if run.len() > 1 {
                    clip.add(egui::Shape::line(std::mem::take(run), if moved { Stroke::new(2.0, CORR) } else { Stroke::new(1.2, ORIG) }));
                }
                run.clear();
            };
            for f in fa..fb {
                let v = t.midi[f];
                if !v.is_finite() || (moved && off[f] == 0.0) {
                    flush(&mut run);
                    continue;
                }
                run.push(Pos2::new(x_of(f as f64), y_of(v + if moved { off[f] / 100.0 } else { 0.0 })));
            }
            flush(&mut run);
        }
        // the bumps: a handle on the edited pitch at each one's centre, a bar as wide as its sigma each side
        let handle = |b: &Bump| -> Option<Pos2> {
            let f = (b.at.round() as usize).min(t.midi.len().saturating_sub(1));
            t.midi[f].is_finite().then(|| Pos2::new(x_of(b.at), y_of(t.midi[f] + off[f] / 100.0)))
        };
        let handles: Vec<Option<Pos2>> = self.bumps.iter().map(handle).collect();
        for (i, (b, h)) in self.bumps.iter().zip(&handles).enumerate() {
            let Some(h) = *h else { continue };
            let col = if self.sel_bump == Some(i) { SEL } else { ACCENT };
            let w = (b.sigma * HOP * pps) as f32;
            clip.line_segment([Pos2::new(h.x - w, h.y), Pos2::new(h.x + w, h.y)], Stroke::new(1.0, col.gamma_multiply(0.6)));
            clip.add(egui::Shape::convex_polygon(vec![Pos2::new(h.x, h.y - 5.0), Pos2::new(h.x + 5.0, h.y), Pos2::new(h.x, h.y + 5.0), Pos2::new(h.x - 5.0, h.y)], col, Stroke::NONE));
        }
        // the spots: small dots; the one under the mouse (or dragged) larger, with its name and value
        let lit = self.drag.as_ref().filter(|d| d.param != Param::Shift).map(|d| d.param).or_else(|| hover.and_then(spot_at));
        for &(q, at) in &spots {
            let on = lit == Some(q);
            clip.circle(at, if on { 5.0 } else { 3.5 }, if on { SEL } else { NOTE }, Stroke::new(1.0, BG));
            if on {
                let n = &self.notes[spot_note.unwrap()];
                let t = self.t();
                let (name, v) = match q {
                    Param::Start => (t.cell_start, format!("{:.0} %", n.start * 100.0)),
                    Param::End => (t.cell_end, format!("{:.0} %", n.end * 100.0)),
                    Param::Fine | Param::Shift => (t.cell_fine, format!("{:+.1} cent", n.shift)),
                    Param::Gain => (t.cell_volume, format!("{:+.1} dB", n.gain)),
                    Param::Vibrato => (t.cell_vibrato, format!("{:.0} %", n.modulation * 100.0)),
                    Param::Drift => (t.cell_drift, format!("{:.0} %", n.drift * 100.0)),
                };
                let below = SPOTS.iter().position(|s| *s == q).unwrap() >= 3;
                let (anchor, dy) = if below { (egui::Align2::CENTER_TOP, 9.0) } else { (egui::Align2::CENTER_BOTTOM, -9.0) };
                clip.text(at + Vec2::new(0.0, dy), anchor, format!("{name} {v}"), egui::FontId::proportional(11.0), TEXT);
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            }
        }
        let now = self.now();
        let px = x_of(now / HOP);
        p.line_segment([Pos2::new(px, r.top()), Pos2::new(px, r.bottom())], Stroke::new(1.5, ACCENT));

        // ---- the mouse
        let mods = ui.input(|i| i.modifiers);
        if resp.hovered() {
            let (scroll, hover) = ui.input(|i| (i.smooth_scroll_delta, i.pointer.hover_pos()));
            if let (true, Some(h)) = (scroll != Vec2::ZERO, hover) {
                if mods.command {
                    let at = t_of(h.x);
                    self.pps = (self.pps * (scroll.y as f64 * 0.004).exp()).clamp(5.0, 2000.0);
                    self.t0 = (at - (h.x - area.left()) as f64 / self.pps).max(0.0);
                } else if mods.shift {
                    let at = m_of(h.y);
                    self.ppn = (self.ppn * ((scroll.y + scroll.x) as f64 * 0.004).exp()).clamp(4.0, 60.0);
                    self.top = at + (h.y - area.top()) as f64 / self.ppn;
                } else if mods.alt {
                    self.t0 = (self.t0 - scroll.y as f64 / self.pps).max(0.0);
                } else {
                    self.top += scroll.y as f64 / self.ppn;
                    self.t0 = (self.t0 - scroll.x as f64 / self.pps).max(0.0);
                }
            }
        }
        let pos = resp.interact_pointer_pos();
        // taken from the take before the mouse changes anything
        let n_frames = t.midi.len();
        let voiced_there = pos.is_some_and(|c| {
            let f = (t_of(c.x) / HOP).round();
            f >= 0.0 && (f as usize) < n_frames && t.midi[f as usize].is_finite()
        });
        // a drag counts from where the button went down (egui starts it only after a few pixels: counting from there
        // lost that distance)
        let pos_down = if resp.drag_started() { ui.input(|i| i.pointer.press_origin()).or(pos) } else { pos };
        // the pitch tool: a note pressed sounds as it is now
        if self.tool == Tool::Pitch && resp.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
            if let Some(i) = ui.input(|i| i.pointer.press_origin()).and_then(|c| self.note_at(t_of(c.x), m_of(c.y))) {
                self.cue_note(i);
            }
        }
        if let (true, Some(c)) = (resp.clicked() || resp.drag_started(), pos_down) {
            if c.x < area.left() && c.y >= area.top() {
                // a piano key: it sounds (on the right of a black key's lane the white key is there, as drawn)
                let y = m_of(c.y);
                let mut m = y.round();
                if c.x > r.left() + KEYS * 0.62 && [1, 3, 6, 8, 10].contains(&(m as i64).rem_euclid(12)) {
                    m += if y > m { 1.0 } else { -1.0 };
                }
                self.cue(m);
            } else if c.y < area.top() {
                let playing = self.play.is_some();
                self.stop();
                self.playhead = t_of(c.x).max(0.0);
                if playing {
                    self.start(self.playhead);
                }
            } else if resp.drag_started_by(egui::PointerButton::Middle) {
            } else if self.tool == Tool::Push {
                // on a handle: that bump (a drag moves it); elsewhere on a voiced frame: a drag makes one there
                self.sel.clear();
                let hit = handles.iter().position(|h| h.is_some_and(|h| h.distance(c) <= 9.0));
                let f = (t_of(c.x) / HOP).round();
                match hit {
                    Some(i) => {
                        self.sel_bump = Some(i);
                        if resp.drag_started() {
                            self.bump_drag = Some((self.bumps.clone(), c, self.bumps[i].cents, self.bumps[i].at, false));
                        }
                    }
                    None if resp.drag_started() && voiced_there => {
                        let before = self.bumps.clone();
                        self.bumps.push(Bump { at: f, sigma: self.bump_sigma, cents: 0.0 });
                        self.sel_bump = Some(self.bumps.len() - 1);
                        self.bump_drag = Some((before, c, 0.0, f, true));
                    }
                    None => self.sel_bump = None,
                }
            } else {
                self.sel_bump = None;
                // a spot of the pitch tool, else the note itself
                let spot = if self.tool == Tool::Pitch { spot_at(c) } else { None };
                let hit = if spot.is_some() { spot_note } else { self.note_at(t_of(c.x), m_of(c.y)) };
                match hit {
                    Some(i) if self.tool == Tool::Scissors => {
                        if resp.clicked() {
                            self.sel = BTreeSet::from([i]);
                            self.split(Some((t_of(c.x) / HOP).round() as usize));
                        }
                    }
                    Some(i) => {
                        if mods.shift || mods.command {
                            if !self.sel.remove(&i) {
                                self.sel.insert(i);
                            }
                        } else if !self.sel.contains(&i) {
                            self.sel = BTreeSet::from([i]);
                        }
                        if resp.drag_started() {
                            let param = spot.unwrap_or(App::param(self.tool));
                            let start = self.sel.iter().map(|&k| (k, App::value(&self.notes[k], param))).collect();
                            let g = &self.notes[i];
                            let cued = (g.pitch + g.shift / 100.0).round() as i64;
                            self.drag = Some(Drag { param, y0: c.y, before: self.notes.clone(), start, grabbed: i, cued });
                        }
                    }
                    None => {
                        if !mods.shift && !mods.command {
                            self.sel.clear();
                        }
                        if resp.drag_started() && !mods.command && self.tool != Tool::Scissors {
                            self.box_from = Some(c);
                        }
                    }
                }
            }
        }
        // a double click: with a tool, its value; with the pitch tool, a spot's
        if resp.double_clicked() && !matches!(self.tool, Tool::Scissors | Tool::Push) {
            // (the button is up again when the second click counts: the last place the mouse was)
            let where_ = pos.or(ui.input(|i| i.pointer.latest_pos()));
            let target = match (self.tool, where_) {
                (Tool::Pitch, Some(c)) => spot_at(c).zip(spot_note),
                (_, Some(c)) if self.tool != Tool::Pitch => self.note_at(t_of(c.x), m_of(c.y)).map(|i| (App::param(self.tool), i)),
                _ => None,
            };
            if let Some((param, i)) = target {
                let before = self.notes.clone();
                // the clicked note says flat or back for all the chosen ones
                let mut clicked = self.notes[i].clone();
                App::reset(&mut clicked, param);
                let to = App::value(&clicked, param);
                for k in self.sel.clone() {
                    match param {
                        Param::Fine | Param::Shift => App::reset(&mut self.notes[k], param),
                        _ => App::set(&mut self.notes[k], param, to),
                    }
                }
                self.commit(before);
            }
        }
        if resp.dragged_by(egui::PointerButton::Middle) || (resp.dragged() && self.drag.is_none() && mods.command) {
            let d = resp.drag_delta();
            self.t0 = (self.t0 - d.x as f64 / self.pps).max(0.0);
            self.top += d.y as f64 / self.ppn;
        }
        let mut reached = None;
        if let (Some(d), Some(c)) = (&self.drag, pos) {
            let dm = (d.y0 - c.y) as f64 / self.ppn; // semitones dragged
            for &(k, v0) in &d.start {
                let v = match d.param {
                    Param::Shift => {
                        let mut cents = dm * 100.0;
                        if self.snap && !mods.alt {
                            // the grabbed note lands on a semitone, the others move with it
                            let g = &d.before[d.grabbed];
                            let x = g.pitch + (g.shift + cents) / 100.0;
                            let target = self.scale.map_or(x.round(), |k| k.nearest(x));
                            cents = (target - g.pitch) * 100.0 - g.shift;
                        }
                        v0 + cents
                    }
                    // a quarter of the pitch tool's pace, never snapped
                    Param::Fine => v0 + dm * 25.0,
                    Param::Vibrato | Param::Drift | Param::Start | Param::End => v0 + dm * 0.25,
                    Param::Gain => v0 + dm,
                };
                App::set(&mut self.notes[k], d.param, v);
            }
            // the pitch tool: the grabbed note sounds at each semitone it reaches, moved there
            if d.param == Param::Shift && self.tool == Tool::Pitch {
                let g = &self.notes[d.grabbed];
                let m = g.pitch + g.shift / 100.0;
                if m.round() as i64 != d.cued {
                    reached = Some(m);
                }
            }
        }
        if let Some(m) = reached {
            let d = self.drag.as_mut().unwrap();
            d.cued = m.round() as i64;
            let g = d.grabbed;
            self.cue_note(g);
        }
        if let (Some((_, c0, cents0, at0, made)), Some(c), Some(i)) = (&self.bump_drag, pos, self.sel_bump) {
            let frames = n_frames as f64;
            self.bumps[i].cents = ((cents0 + (c0.y - c.y) as f64 / self.ppn * 100.0) * 10.0).round() / 10.0;
            if !made {
                self.bumps[i].at = (at0 + (c.x - c0.x) as f64 / self.pps / HOP).clamp(0.0, frames - 1.0);
            }
        }
        if let (Some(a), Some(c)) = (self.box_from, pos) {
            p.rect_stroke(Rect::from_two_pos(a, c), 0.0, Stroke::new(1.0, SEL), egui::StrokeKind::Inside);
            if resp.drag_stopped() {
                let (ta, tb) = (t_of(a.x.min(c.x)), t_of(a.x.max(c.x)));
                let (ma, mb) = (m_of(a.y.max(c.y)), m_of(a.y.min(c.y)));
                for (i, n) in self.notes.iter().enumerate() {
                    let m = n.pitch + n.shift / 100.0;
                    if n.b as f64 * HOP >= ta && n.a as f64 * HOP <= tb && m >= ma && m <= mb {
                        self.sel.insert(i);
                    }
                }
            }
        }
        if resp.drag_stopped() {
            self.box_from = None;
            if let Some(d) = self.drag.take() {
                self.commit(d.before);
            }
            if let Some((before, ..)) = self.bump_drag.take() {
                // a push of nothing is not kept
                if let Some(i) = self.sel_bump.filter(|i| self.bumps[*i].cents == 0.0) {
                    self.bumps.remove(i);
                    self.sel_bump = None;
                }
                self.commit_bumps(before);
            }
        }
    }
}

impl App {
    /// one frame of the editor, filling `root`
    pub fn frame(&mut self, root: &mut egui::Ui) {
        let ctx = &root.ctx().clone();
        if let Some(rx) = &self.loading {
            if let Ok(res) = rx.try_recv() {
                self.loading = None;
                match res {
                    Ok(t) => {
                        self.notes = notes(&t.midi);
                        self.rendered = t.x.clone();
                        self.take32 = std::sync::Arc::new(t.x.iter().map(|v| *v as f32).collect());
                        self.rend32 = self.take32.clone();
                        if let Some(first) = self.notes.first() {
                            self.t0 = (first.a as f64 * HOP - 1.0).max(0.0);
                            let (lo, hi) = self.notes.iter().fold((f64::MAX, f64::MIN), |(l, h), n| (l.min(n.pitch), h.max(n.pitch)));
                            self.top = hi + 4.0;
                            self.ppn = (560.0 / (hi - lo + 8.0)).clamp(8.0, 30.0);
                        }
                        self.status = fill(self.t().notes, &[&self.notes.len()]);
                        self.renderer = Some(Renderer::start(&t, ctx.clone()));
                        self.take = Some(t);
                        if self.load_project() {
                            self.render();
                            self.status = fill(self.t().notes, &[&self.notes.len()]);
                        }
                        // PE_DEMO=seconds: that note up a semitone and selected, the view on it (for screenshots)
                        if let Some(at) = std::env::var("PE_DEMO").ok().and_then(|v| v.parse::<f64>().ok()) {
                            if let Some(i) = self.notes.iter().position(|n| (n.a as f64 * HOP..n.b as f64 * HOP).contains(&at)) {
                                let before = self.notes.clone();
                                self.notes[i].shift = ((self.notes[i].pitch.round() + 1.0 - self.notes[i].pitch) * 1000.0).round() / 10.0;
                                if let Some(n) = self.notes.get(i + 2) {
                                    self.bumps.push(Bump { at: (n.a + n.b) as f64 / 2.0, sigma: 12.0, cents: 70.0 });
                                }
                                if let Some(n) = self.notes.get_mut(i + 3) {
                                    n.shift = -40.0;
                                }
                                self.sel = BTreeSet::from([i]);
                                self.scale = std::env::var("PE_SCALE").ok().and_then(|s| Scale::parse(&s));
                                self.t0 = at - 1.5;
                                self.commit(before);
                            }
                        }
                    }
                    Err(e) => self.status = fill(self.t().open_failed, &[&e]),
                }
            }
        }
        self.take_renders(false);
        if ctx.memory(|m| m.focused().is_none()) {
            self.keys(ctx);
        }
        if self.play.is_some() {
            let (playing, at) = self.player.as_ref().map_or((false, self.playhead), |p| p.state());
            if !playing {
                self.playhead = at;
                self.play = None;
            } else {
                let now = self.now();
                if (now - self.t0) * self.pps > ctx.content_rect().width() as f64 * 0.85 {
                    self.t0 = now - ctx.content_rect().width() as f64 * 0.15 / self.pps;
                }
                ctx.request_repaint();
            }
        }
        egui::Panel::top("bar").exact_size(44.0).show(root, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(egui::RichText::new("Kotone").strong());
                ui.label(egui::RichText::new(match &self.take {
                    Some(t) => format!("{} · {} Hz", self.name, t.rate),
                    None => self.name.clone(),
                }).color(MUTED).monospace());
                ui.add_space(16.0);
                let t = self.t();
                // the tools as icons; the name, the key and what it does on hovering
                for (k, tool) in TOOLS.into_iter().enumerate() {
                    let on = self.tool == tool;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(32.0, 28.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, t.tools[k]));
                    let name = t.tools[k].split_once(' ').map_or(t.tools[k], |x| x.1);
                    let resp = resp.on_hover_text(format!("{name} ({})\n{}", k + 1, t.tool_tips[k]));
                    let fill = if on { ACCENT.gamma_multiply(0.28) } else if resp.hovered() { GRID } else { Color32::TRANSPARENT };
                    ui.painter().rect_filled(rect, 5.0, fill);
                    tool_icon(ui.painter(), rect.shrink2(Vec2::new(6.0, 5.0)), tool, if on { ACCENT } else if resp.hovered() { TEXT } else { MUTED });
                    if resp.clicked() {
                        self.tool = tool;
                    }
                }
                ui.add_space(16.0);
                if ui.add_enabled(!self.undo.is_empty(), egui::Button::new(t.undo)).on_hover_text(t.undo_tip).clicked() {
                    self.undo_step();
                }
                if ui.add_enabled(!self.redo.is_empty(), egui::Button::new(t.redo)).on_hover_text(t.redo_tip).clicked() {
                    self.redo_step();
                }
                ui.add_space(16.0);
                // drawn, not a glyph: ▶ and ❚ are in neither bundled typeface (CI: tofu without the system's CJK font)
                let playing = self.play.is_some();
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(32.0, 24.0), egui::Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t.play_tip));
                let vis = ui.style().interact(&resp);
                ui.painter().rect_filled(rect, vis.corner_radius, vis.weak_bg_fill);
                let (c, col) = (rect.center(), if resp.hovered() { TEXT } else { MUTED });
                if playing {
                    for dx in [-3.5, 3.5] {
                        ui.painter().rect_filled(Rect::from_center_size(c + Vec2::new(dx, 0.0), Vec2::new(3.0, 11.0)), 0.5, col);
                    }
                } else {
                    let pts = vec![c + Vec2::new(-4.0, -6.0), c + Vec2::new(6.0, 0.0), c + Vec2::new(-4.0, 6.0)];
                    ui.painter().add(egui::Shape::convex_polygon(pts, col, egui::Stroke::NONE));
                }
                if resp.on_hover_text(t.play_tip).clicked() {
                    if self.play.is_some() {
                        self.playhead = self.now();
                        self.stop();
                    } else {
                        self.start(self.playhead);
                    }
                }
                if ui.selectable_label(self.listen_take, if self.listen_take { t.original } else { t.edited }).on_hover_text(t.listen_tip).clicked() {
                    self.listen_take = !self.listen_take;
                    if self.play.is_some() {
                        let at = self.now();
                        self.start(at);
                    }
                }
                ui.toggle_value(&mut self.snap, t.snap).on_hover_text(t.snap_tip);
                // the key, by hand only: nothing here looks at the take
                let names = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];
                let label = |k: Option<Scale>| match k {
                    None => t.chromatic.to_string(),
                    Some(k) => format!("{} {}", names[k.root as usize], if k.minor { t.minor } else { t.major }),
                };
                let before = self.scale;
                let tag = ui.label(t.key);
                egui::ComboBox::from_id_salt("scale").selected_text(label(self.scale)).height(480.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.scale, None, label(None));
                    for minor in [false, true] {
                        ui.separator();
                        for root in 0..12u8 {
                            let k = Some(Scale { root, minor });
                            ui.selectable_value(&mut self.scale, k, label(k));
                        }
                    }
                })
                .response
                .labelled_by(tag.id);
                if self.scale != before {
                    self.dirty = true;
                    self.report();
                }
                if !self.path.is_empty() {
                    if ui.button(if self.dirty { format!("{} ●", t.save) } else { t.save.to_string() }).on_hover_text("Ctrl+S").clicked() {
                        self.save();
                    }
                    if ui.button(t.export).on_hover_text(t.export_tip).clicked() {
                        self.export();
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(&self.status).color(MUTED));
                });
            });
        });
        egui::Panel::bottom("cells").exact_size(58.0).show(root, |ui| {
            ui.horizontal_centered(|ui| {
                let one = (self.sel.len() == 1).then(|| self.notes[*self.sel.iter().next().unwrap()].clone());
                let c3 = self.middle_c3;
                let t = self.t();
                let name = |m: f64| {
                    let near = m.round() as i64;
                    format!("{} {:+.0} cent", note_name(near, c3), (m - near as f64) * 100.0)
                };
                let cells: [(&str, String, Color32); 6] = match &one {
                    Some(n) => [
                        (t.cell_pitch, name(n.pitch + n.shift / 100.0), TEXT),
                        (t.cell_shift, format!("{:+.1} cent", n.shift), if n.shift > 0.0 { UP } else if n.shift < 0.0 { DOWN } else { TEXT }),
                        (t.cell_vibrato, format!("{:.0} %", n.modulation * 100.0), TEXT),
                        (t.cell_drift, format!("{:.0} %", n.drift * 100.0), TEXT),
                        (t.cell_volume, format!("{:+.1} dB", n.gain), TEXT),
                        (t.cell_ends, format!("{:.0} / {:.0} %", n.start * 100.0, n.end * 100.0), TEXT),
                    ],
                    None => [
                        (t.cell_pitch, "—".into(), MUTED),
                        (t.cell_shift, "—".into(), MUTED),
                        (t.cell_vibrato, "—".into(), MUTED),
                        (t.cell_drift, "—".into(), MUTED),
                        (t.cell_volume, "—".into(), MUTED),
                        (t.cell_ends, "—".into(), MUTED),
                    ],
                };
                for (k, v, col) in cells {
                    egui::Frame::new().stroke(Stroke::new(1.0, GRID)).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                        ui.set_width(118.0);
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(k).size(10.0).color(MUTED));
                            ui.label(egui::RichText::new(v).size(14.0).strong().color(col).monospace());
                        });
                    });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = match &one {
                        Some(n) => fill(t.take_note, &[&name(n.pitch), &format!("{:.2}–{:.2} s", n.a as f64 * HOP, n.b as f64 * HOP)]),
                        None if self.sel_bump.is_some() => {
                            let b = &self.bumps[self.sel_bump.unwrap()];
                            fill(t.bend, &[&format!("{:+.1} cent", b.cents), &format!("{:.0} ms", b.sigma * HOP * 1000.0)])
                        }
                        None if self.sel.len() > 1 => fill(t.selected, &[&self.sel.len()]),
                        None => String::new(),
                    };
                    ui.label(egui::RichText::new(text).color(MUTED).monospace().size(11.0));
                });
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG)).show(root, |ui| self.roll(ui));
        // PE_SHOT=path: a screenshot once the take is shown, then quit (for the tests)
        if let (Some((path, n)), true) = (&mut self.shot, self.take.is_some()) {
            *n += 1;
            if *n == 20 {
                let (path, ctx2) = (path.clone(), ctx.clone());
                ctx.request_screenshot(move |img| {
                    let mut out = format!("PE1 {} {}\n", img.width(), img.height()).into_bytes();
                    out.extend(img.pixels.iter().flat_map(|c| c.to_array()));
                    let _ = std::fs::write(&path, &out);
                    ctx2.send_viewport_cmd(egui::ViewportCommand::Close);
                });
            }
            ctx.request_repaint();
        }
    }

    /// playback stopped (the window closes)
    pub fn close(&mut self) {
        self.stop();
    }
}

#[cfg(feature = "standalone")]
impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(root);
    }

    fn on_exit(&mut self) {
        self.close();
    }
}

#[cfg(all(test, feature = "standalone"))]
mod tests {
    use super::*;
    use egui::Modifiers;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    /// the cues reach the output at its rate: the same length in time, the same values at the same times
    #[test]
    fn cues_are_resampled() {
        let x: Vec<f32> = (0..441).map(|i| i as f32).collect();
        let y = resample(&x, 44100.0, 48000.0);
        assert_eq!(y.len(), 479); // the last sample at 478 / 48000 s, within the 440 / 44100 s of x
        assert!((y[48] - 44.1).abs() < 1e-3 && (y[478] - 439.1625).abs() < 1e-3, "{} {}", y[48], y[478]);
        assert_eq!(resample(&x, 48000.0, 48000.0), x);
    }

    /// a made take in a temporary folder (4 s at 48 kHz: A3 from 0.5 s to 1.5 s, C4 to 2.5 s, five harmonics) with its
    /// f0 in the cache folder, so the app opens it without the network
    fn take(dir: &std::path::Path) -> String {
        let (x, f0, rate) = made();
        let path = dir.join("made.wav");
        let mut w = hound::WavWriter::create(&path, hound::WavSpec { channels: 1, sample_rate: rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float }).unwrap();
        x.iter().for_each(|v| w.write_sample(*v).unwrap());
        w.finalize().unwrap();
        let cache = dir.join("cache/kotone");
        std::fs::create_dir_all(&cache).unwrap();
        let xs: Vec<f64> = x.iter().map(|v| *v as f64).collect();
        std::fs::write(cache.join(cache_name("made", &xs, rate)), f0.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
        std::env::set_var("PE_CACHE", &cache);
        path.to_string_lossy().into()
    }

    /// the made take's samples, f0 and rate
    fn made() -> (Vec<f32>, Vec<f64>, u32) {
        let rate = 48000u32;
        let hz = |f: usize| if (50..150).contains(&f) { 220.0 } else if (150..250).contains(&f) { 261.6256 } else { 0.0 };
        let mut phase = 0f64;
        let x: Vec<f32> = (0..4 * rate as usize)
            .map(|i| {
                let f = hz(i / 480);
                phase += 2.0 * std::f64::consts::PI * f / rate as f64;
                if f > 0.0 { (1..=5).map(|k| (phase * k as f64).sin() / k as f64).sum::<f64>() as f32 * 0.2 } else { 0.0 }
            })
            .collect();
        let f0 = (0..400).map(|f| hz(f) as f64).collect();
        (x, f0, rate)
    }

    fn open<'a>(path: &str) -> Harness<'a, App> {
        let p = path.to_string();
        // a step is a frame of a 60 Hz screen (the harness's own quarter second makes two clicks never a double click)
        let mut h = Harness::builder().with_step_dt(1.0 / 60.0).build_eframe(move |cc| App::new(&cc.egui_ctx, Source::File(p), "no-models".into(), Box::new(|| Err("no output in the tests".into())), None));
        h.set_size(Vec2::new(1280.0, 720.0));
        for _ in 0..500 {
            h.step();
            if h.state().take.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(h.state().take.is_some(), "the take did not load: {}", h.state().status);
        h.run_steps(3);
        h.state_mut().take_renders(true);
        h
    }

    /// where note `i` is on the screen (its middle)
    fn at(h: &Harness<App>, i: usize) -> Pos2 {
        let a = h.state();
        let n = &a.notes[i];
        Pos2::new(a.area.left() + (((n.a + n.b) as f64 / 2.0 * HOP - a.t0) * a.pps) as f32, a.area.top() + ((a.top - (n.pitch + n.shift / 100.0)) * a.ppn) as f32)
    }

    fn drag(h: &mut Harness<App>, from: Pos2, to: Pos2) {
        h.hover_at(from);
        h.step();
        h.drag_at(from);
        h.step();
        for k in 1..=8 {
            h.hover_at(from + (to - from) * (k as f32 / 8.0));
            h.step();
        }
        h.drop_at(to);
        h.run_steps(3);
    }

    fn click(h: &mut Harness<App>, at: Pos2) {
        h.hover_at(at);
        h.step();
        h.drag_at(at);
        h.step();
        h.drop_at(at);
        h.step();
    }

    /// the mouse and the keys on a made take: the pitch drag with its snap, R, undo and redo, cutting and joining,
    /// the vibrato tool's double click, the gain drag, the push tool, the box, saving, opening again, exporting
    fn i_sel(h: &Harness<'_, App>) -> usize {
        *h.state().sel.iter().next().unwrap()
    }

    /// a take handed over as audio (a plug-in's): edited, the hook told the project and f0; the project rendered
    /// without a window is the editor's render sample for sample; opened again with it, the same notes
    #[test]
    fn audio_handed_over() {
        let (x32, f0, rate) = made();
        let x: Vec<f64> = x32.iter().map(|v| *v as f64).collect();
        let told: std::rc::Rc<std::cell::RefCell<Option<(String, usize)>>> = Default::default();
        let open_audio = |project: Option<String>, told: std::rc::Rc<std::cell::RefCell<Option<(String, usize)>>>| {
            let (x, f0) = (x.clone(), f0.clone());
            let mut h = Harness::builder().with_step_dt(1.0 / 60.0).build_eframe(move |cc| {
                let hook: OnChange = Box::new(move |j: &str, f: &[f64]| *told.borrow_mut() = Some((j.to_string(), f.len())));
                App::new(&cc.egui_ctx, Source::Audio { name: "captured".into(), x, rate, f0: Some(f0), project }, "no-models".into(), Box::new(|| Err("none".into())), Some(hook))
            });
            h.set_size(Vec2::new(1280.0, 720.0));
            for _ in 0..500 {
                h.step();
                if h.state().take.is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(h.state().take.is_some(), "{}", h.state().status);
            h.run_steps(3);
            h
        };
        let mut h = open_audio(None, told.clone());
        assert!(h.state().path.is_empty() && h.state().name == "captured");
        assert!(h.query_by_label(h.state().t().save).is_none(), "no save button: the host keeps it");
        let ppn = h.state().ppn as f32;
        let p = at(&h, 0);
        drag(&mut h, p, p - Vec2::new(0.0, 1.2 * ppn));
        h.state_mut().take_renders(true);
        let (json, n) = told.borrow().clone().expect("the hook told");
        assert_eq!(n, f0.len());
        assert!(json.contains("\"shift\":100"), "{json}");
        let xs: Vec<f32> = x.iter().map(|v| *v as f32).collect();
        let headless = render_project(&xs, rate, &f0, &json).unwrap();
        let shown: Vec<f32> = h.state().rendered.iter().map(|v| *v as f32).collect();
        let worst = headless.iter().zip(&shown).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
        assert!(headless.len() == shown.len() && worst < 1e-6, "without a window: {worst}");
        assert!(render_project(&xs, rate, &f0, "{}").is_none() && render_project(&xs, rate, &f0[..10], &json).is_none());
        let notes = h.state().notes.clone();
        let before = h.state().history();
        assert_eq!(before.undo.len(), 1);
        drop(h);
        let mut h2 = open_audio(Some(json), Default::default());
        assert_eq!(h2.state().notes, notes, "opened again with its project");
        // its undo history handed back (a DAW's window closed and opened again): the drag undone there
        h2.state_mut().set_history(before);
        assert!(h2.state_mut().undo());
        assert!(h2.state().notes.iter().all(|n| n.shift == 0.0), "undone after opening again");
        assert!(!h2.state_mut().undo(), "nothing more to undo");
        // and an edit from outside, undoable
        let edited = project_json(&notes, &[], None);
        assert!(h2.state_mut().edit(&edited));
        assert_eq!(h2.state().notes, notes);
        assert!(h2.state_mut().undo() && h2.state().notes.iter().all(|n| n.shift == 0.0));
    }

    #[test]
    fn note_names() {
        assert_eq!([note_name(60, false), note_name(59, false), note_name(69, false), note_name(61, false)], ["C4", "B3", "A4", "C♯4"]);
        assert_eq!([note_name(60, true), note_name(59, true), note_name(0, true)], ["C3", "B2", "C-2"]);
    }

    /// the pitch tool's spots on a note (as Logic's Flex Pitch): the start's movement dragged and double-clicked flat,
    /// the fine pitch dragged without the snap; both kept in the project
    #[test]
    fn the_pitch_tools_spots() {
        let dir = std::env::temp_dir().join(format!("kotone-test-spots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // (the settings stay the other test's: the environment is the process's; the folder stays too, as its cache)
        let path = take(&dir);
        let mut h = open(&path);
        let spot = |h: &Harness<App>, k: usize| {
            let a = h.state();
            let n = &a.notes[0];
            let x = |f: usize| a.area.left() + ((f as f64 * HOP - a.t0) * a.pps) as f32;
            let yc = a.area.top() + ((a.top - (n.pitch + n.shift / 100.0)) * a.ppn) as f32;
            let dy = 0.48 * a.ppn as f32 + 6.0;
            let xs = [x(n.a) + 10.0, (x(n.a) + x(n.b)) / 2.0, x(n.b) - 10.0];
            Pos2::new(xs[k % 3], if k < 3 { yc - dy } else { yc + dy })
        };
        let ppn = h.state().ppn as f32;
        // the start (above, on the left) dragged down two semitones' distance: half its movement
        let s = spot(&h, 0);
        drag(&mut h, s, s + Vec2::new(0.0, 2.0 * ppn));
        {
            let n = &h.state().notes[0];
            assert_eq!((n.start, n.end, n.shift, n.modulation, n.drift), (0.5, 1.0, 0.0, 1.0, 1.0), "the start only");
            assert!(h.state().sel.contains(&0) && !h.state().undo.is_empty());
        }
        // a double click on it: flat
        let s = spot(&h, 0);
        click(&mut h, s);
        click(&mut h, s);
        h.run_steps(2);
        assert_eq!(h.state().notes[0].start, 0.0, "flat");
        // the fine pitch (above, in the middle) a semitone's distance up: 25 cents, not snapped
        let s = spot(&h, 1);
        drag(&mut h, s, s - Vec2::new(0.0, ppn));
        assert_eq!(h.state().notes[0].shift, 25.0, "fine");
        // the vibrato (below, in the middle) and the volume (below, on the left)
        let s = spot(&h, 4);
        drag(&mut h, s, s + Vec2::new(0.0, 2.0 * ppn));
        let s = spot(&h, 3);
        drag(&mut h, s, s - Vec2::new(0.0, 3.0 * ppn));
        let n = h.state().notes[0].clone();
        assert_eq!((n.modulation, n.gain), (0.5, 3.0), "vibrato and volume");
        // kept in the project
        let text = project_json(&h.state().notes, &[], None);
        let (back, _, _) = parse_project(&text, 400).unwrap();
        assert_eq!(back[0], n);
        // an older project (no start or end): as sung
        let old = text.replace(",\"start\":0,\"end\":1", "");
        assert!(old.len() < text.len());
        assert_eq!(parse_project(&old, 400).unwrap().0[0].start, 1.0);
    }

    #[test]
    fn the_editor_by_mouse_and_keys() {
        let dir = std::env::temp_dir().join(format!("kotone-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = take(&dir);
        std::env::set_var("PE_SETTINGS", dir.join("settings.json"));
        let mut h = open(&path);
        {
            let a = h.state();
            assert_eq!(a.notes.len(), 2, "two notes");
            assert!((a.notes[0].pitch - 57.0).abs() < 0.01 && (a.notes[1].pitch - 60.0).abs() < 0.01);
            assert_eq!((a.notes[0].a, a.notes[0].b, a.notes[1].b), (50, 150, 250));
        }
        let ppn = h.state().ppn as f32;
        // the pitch tool: dragged up 1.2 semitones' distance it lands on the semitone above
        let p = at(&h, 0);
        drag(&mut h, p, p - Vec2::new(0.0, 1.2 * ppn));
        // the render comes from its thread: the status says so meanwhile, then the audio is there
        // (the render comes from its thread; the status meanwhile says it is processing)
        h.state_mut().take_renders(true);
        assert!(h.state().renderer.as_ref().is_some_and(|r| r.done == r.gen) && h.state().status.is_empty(), "{}", h.state().status);
        let a = h.state();
        assert!((a.notes[0].pitch + a.notes[0].shift / 100.0 - 58.0).abs() < 1e-3, "snapped: shift {}", a.notes[0].shift);
        assert!(a.sel.contains(&0) && a.dirty);
        assert_eq!(a.cued, Some(58.0), "the semitone reached sounded");
        // the note itself sounded there (1 s at 48 kHz: the whole note), not a tone
        assert_eq!(a.cued_note, Some((0, 48000)), "the note itself sounded");
        // and at the render's pitch: the period of the cue's middle against the render's there (PSOLA started at the
        // note, not with the render's context, so the waveforms are not aligned sample for sample)
        {
            let s0 = frame_sample(50, 48000);
            let period = |x: &dyn Fn(usize) -> f64| {
                // the lag of the autocorrelation's peak between 2 and 6 ms (one period, not two), over 0.3 s in the middle
                let (a, n) = (12000, 14400);
                let r = |lag: usize| (a..a + n).map(|k| x(k) * x(k + lag)).sum::<f64>();
                (96..300).max_by(|&p, &q| r(p).total_cmp(&r(q))).unwrap()
            };
            let (cue, out) = (&a.last_cue, &a.rendered);
            let (pc, pr) = (period(&|k| cue[k] as f64), period(&|k| out[s0 + k]));
            let want = 48000.0 / (440.0 * 2f64.powf((58.0 - 69.0) / 12.0));
            eprintln!("periods: cue {pc}, render {pr}, A#3 {want:.1} samples");
            assert!(pc == pr && (pc as f64 - want).abs() < 1.0, "the cue at the render's pitch: {pc} {pr} {want}");
        }
        let (x, y) = (&a.take.as_ref().unwrap().x, &a.rendered);
        let differs = |s0: usize, s1: usize| (s0..s1).any(|i| (x[i] - y[i]).abs() > 1e-4);
        assert!(differs(30000, 60000), "the note's audio changed");
        assert!(!differs(0, 20000) && !differs(80000, x.len()), "the rest is the take");
        // Alt: no snap
        let p = at(&h, 1);
        h.event(egui::Event::ModifiersChanged(Modifiers::ALT));
        drag(&mut h, p, p - Vec2::new(0.0, 0.33 * ppn));
        h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
        h.step();
        let s1 = h.state().notes[1].shift;
        assert!(s1 > 20.0 && s1 < 45.0 && h.state().sel.contains(&1), "free drag: {s1}");
        // R, undo, redo
        h.key_press(Key::R);
        h.run_steps(2);
        assert_eq!(h.state().notes[1].shift, 0.0);
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
        assert_eq!(h.state().notes[1].shift, s1, "undo");
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
        h.run_steps(2);
        assert_eq!(h.state().notes[1].shift, 0.0, "redo");
        // the same by the toolbar's buttons
        h.get_by_label(h.state().t().undo).click();
        h.run_steps(2);
        assert_eq!(h.state().notes[1].shift, s1, "the undo button");
        h.get_by_label(h.state().t().redo).click();
        h.run_steps(2);
        assert_eq!(h.state().notes[1].shift, 0.0, "the redo button");
        // X cuts the selected note (a steady one: in its middle), J joins the two parts again
        let p = at(&h, 1);
        click(&mut h, p);
        h.key_press(Key::X);
        h.run_steps(2);
        assert_eq!(h.state().notes.iter().map(|n| (n.a, n.b)).collect::<Vec<_>>(), vec![(50, 150), (150, 200), (200, 250)]);
        assert_eq!(h.state().sel.len(), 2);
        h.key_press(Key::J);
        h.run_steps(2);
        assert_eq!(h.state().notes.len(), 2, "joined");
        // the scissors: a click cuts there
        h.key_press(Key::Num5);
        h.step();
        let p = at(&h, 1) + Vec2::new(0.2 * h.state().pps as f32, 0.0);
        click(&mut h, p);
        h.run_steps(2);
        assert_eq!(h.state().notes.len(), 3);
        assert!((h.state().notes[1].b as i64 - 220).abs() <= 1, "cut at the click: {}", h.state().notes[1].b);
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
        assert_eq!(h.state().notes.len(), 2);
        // the gain tool: three semitones' distance down is -3 dB
        h.key_press(Key::Num4);
        h.step();
        let p = at(&h, 1);
        drag(&mut h, p, p + Vec2::new(0.0, 3.0 * ppn));
        assert_eq!(h.state().notes[1].gain, -3.0);
        // the vibrato tool: a double click flattens
        h.key_press(Key::Num2);
        h.step();
        let p = at(&h, 1);
        click(&mut h, p);
        click(&mut h, p);
        h.run_steps(2);
        assert_eq!(h.state().notes[1].modulation, 0.0, "double click");
        // the push tool: a drag on the curve makes a bump there, Delete removes it
        h.key_press(Key::Num6);
        h.step();
        let p = at(&h, 1);
        drag(&mut h, p, p - Vec2::new(0.0, 0.5 * ppn));
        let a = h.state();
        assert_eq!(a.bumps.len(), 1);
        assert!((a.bumps[0].cents - 50.0).abs() < 8.0 && (a.bumps[0].at - 200.0).abs() < 2.0, "bump {:?}", a.bumps[0]);
        assert_eq!(a.sel_bump, Some(0));
        h.key_press(Key::CloseBracket);
        h.run_steps(2);
        assert_eq!(h.state().bumps[0].sigma, 10.0, "wider");
        // the box (pitch tool): from above left of everything to below right selects both notes
        h.key_press(Key::Num1);
        h.step();
        let area = h.state().area;
        let (p0, p1) = (at(&h, 0), at(&h, 1));
        drag(&mut h, Pos2::new(p0.x - 80.0, p1.y.min(p0.y) - 60.0).max(area.min + Vec2::splat(4.0)), Pos2::new(p1.x + 80.0, p0.y.max(p1.y) + 60.0));
        assert_eq!(h.state().sel.len(), 2, "box");
        // a piano key sounds: a white key, a black key at its left, the white key beside it on the right
        {
            let (a, top, ppn) = (h.state().area, h.state().top, h.state().ppn);
            let y = |m: f64| a.top() + ((top - m) * ppn) as f32;
            for (x, m, want) in [(a.left() - 10.0, 60.0, 60.0), (a.left() - 40.0, 61.0, 61.0), (a.left() - 10.0, 61.2, 62.0), (a.left() - 10.0, 60.8, 60.0)] {
                click(&mut h, Pos2::new(x, y(m)));
                h.run_steps(2);
                assert_eq!(h.state().cued, Some(want), "key at {m}");
            }
        }
        // Home, End: the first and the last note
        h.key_press(Key::End);
        h.step();
        assert_eq!(h.state().sel.iter().copied().collect::<Vec<_>>(), vec![h.state().notes.len() - 1]);
        h.key_press(Key::Home);
        h.step();
        assert_eq!(h.state().sel.iter().copied().collect::<Vec<_>>(), vec![0]);
        // the right button: a menu with the tools
        {
            let c = h.state().area.center();
            h.hover_at(c);
            h.step();
            h.event(egui::Event::PointerButton { pos: c, button: egui::PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE });
            h.step();
            h.event(egui::Event::PointerButton { pos: c, button: egui::PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
            h.run_steps(3);
            let drift = h.state().t().tools[2];
            let items: Vec<_> = h.get_all_by_label(drift).collect();
            assert_eq!(items.len(), 2, "the toolbar and the menu");
            items[1].click();
            h.run_steps(3);
            assert!(h.state().tool == Tool::Drift, "the menu's tool");
            assert_eq!(h.get_all_by_label(drift).count(), 1, "and the menu closed");
            // middle C as C3: chosen in the menu, kept in the settings
            h.event(egui::Event::PointerButton { pos: c, button: egui::PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE });
            h.step();
            h.event(egui::Event::PointerButton { pos: c, button: egui::PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
            h.run_steps(3);
            h.get_by_label(h.state().t().middle_c3).click();
            h.run_steps(3);
            assert!(h.state().middle_c3);
            let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("settings.json")).unwrap()).unwrap();
            assert_eq!(saved["middle_c"], "C3");
            // the other language from the same menu: the tools' names change, and it is kept
            let before = h.state().lang;
            h.event(egui::Event::PointerButton { pos: c, button: egui::PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE });
            h.step();
            h.event(egui::Event::PointerButton { pos: c, button: egui::PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
            h.run_steps(3);
            h.get_by_label(h.state().t().other_language).click();
            h.run_steps(3);
            assert_ne!(h.state().lang, before);
            assert!(h.query_by_label(h.state().t().tools[0]).is_some(), "the toolbar in the other language");
            let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("settings.json")).unwrap()).unwrap();
            assert_eq!(saved["lang"], h.state().lang.code());
            // the rounded typeface from the same menu: kept, and every word on the screen drawn with it (a glyph it
            // lacks would fail the frame)
            h.event(egui::Event::PointerButton { pos: c, button: egui::PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE });
            h.step();
            h.event(egui::Event::PointerButton { pos: c, button: egui::PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
            h.run_steps(3);
            h.get_by_label(h.state().t().font_rounded).click();
            h.run_steps(5);
            assert_eq!(h.state().face, Face::Rounded);
            let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("settings.json")).unwrap()).unwrap();
            assert_eq!(saved["font"], "rounded");
            h.key_press(Key::Num1);
            h.step();
        }
        // a key picked by hand (C major): the arrows step through it, the drag lands in it
        h.get_by_label(h.state().t().key).click();
        h.run_steps(2);
        h.get_by_label(&format!("C {}", h.state().t().major)).click();
        h.run_steps(2);
        assert_eq!(h.state().scale, Some(Scale { root: 0, minor: false }));
        h.key_press(Key::End);
        h.key_press(Key::R);
        h.run_steps(2);
        let last = h.state().notes.len() - 1;
        let m = |h: &Harness<App>| { let n = &h.state().notes[last]; n.pitch + n.shift / 100.0 };
        assert!((m(&h) - 60.0).abs() < 0.02, "C");
        let mut went = Vec::new();
        for _ in 0..3 {
            h.key_press(Key::ArrowUp);
            h.run_steps(2);
            went.push(m(&h).round());
        }
        assert_eq!(went, vec![62.0, 64.0, 65.0], "D, E, F: no C#, no F flat");
        for _ in 0..3 {
            h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        }
        h.run_steps(2);
        assert!((m(&h) - 60.0).abs() < 0.02);
        // dragged 1.2 semitones' distance from C: C# is out of the key, D is nearer than C
        let ppn = h.state().ppn as f32;
        let p = at(&h, last);
        drag(&mut h, p, p - Vec2::new(0.0, 1.2 * ppn));
        assert!((m(&h) - 62.0).abs() < 1e-4, "in the key: {}", m(&h));
        assert!(h.state().cued.is_some_and(|c| (c - 62.0).abs() < 1e-4), "D sounded");
        // 0.7 of a semitone: C# would be nearest, but it is out: back to C
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
        let p = at(&h, last);
        drag(&mut h, p, p - Vec2::new(0.0, 0.7 * ppn));
        assert!((m(&h) - 60.0).abs() < 1e-6 || (m(&h) - 60.0).abs() < 0.02, "C# is out: {}", m(&h));
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
        // Ctrl+0 with one note selected: it fills the roll's width (with the margin) and sits in the middle
        h.key_press(Key::Escape);
        h.key_press(Key::ArrowRight);
        h.step();
        h.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
        h.run_steps(2);
        {
            let a = h.state();
            let i = *a.sel.iter().next().unwrap();
            let n = &a.notes[i];
            let (x0, x1) = (a.area.left() as f64 + (n.a as f64 * HOP - a.t0) * a.pps, a.area.left() as f64 + (n.b as f64 * HOP - a.t0) * a.pps);
            let w = a.area.width() as f64;
            assert!(((x1 - x0) / w - 1.0 / 1.1).abs() < 0.01 && ((x0 + x1) / 2.0 - a.area.center().x as f64).abs() < 1.0, "the note fills the roll: {x0}..{x1} of {w}");
            let y = a.area.top() as f64 + (a.top - (n.pitch + n.shift / 100.0)) * a.ppn;
            assert!((y - a.area.center().y as f64).abs() < a.ppn * 2.1, "and its pitch is in sight");
        }
        // Ctrl+Shift+0: both notes in sight, whatever is selected
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Num0);
        h.run_steps(2);
        {
            let a = h.state();
            let (l, r) = (a.area.left() as f64, a.area.right() as f64);
            let x = |f: usize| l + (f as f64 * HOP - a.t0) * a.pps;
            assert!(x(a.notes[0].a) >= l && x(a.notes[1].b) <= r && x(a.notes[1].b) - x(a.notes[0].a) > 0.85 * (r - l), "all in sight");
            for n in &a.notes {
                let y = a.area.top() as f64 + (a.top - (n.pitch + n.shift / 100.0)) * a.ppn;
                assert!(y > a.area.top() as f64 && y < a.area.bottom() as f64);
            }
        }
        // the keys move the selection: Ctrl+Shift 1 cent, Alt 5 cents, alone a semitone
        let s0 = h.state().notes[i_sel(&h)].shift;
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowUp);
        h.run_steps(2);
        assert!((h.state().notes[i_sel(&h)].shift - s0 - 1.0).abs() < 1e-9, "1 cent");
        h.key_press_modifiers(Modifiers::ALT, Key::ArrowDown);
        h.run_steps(2);
        assert!((h.state().notes[i_sel(&h)].shift - s0 + 4.0).abs() < 1e-9, "5 cents down");
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.step();
        // save, open again: the edits are back
        h.key_press_modifiers(Modifiers::COMMAND, Key::S);
        h.run_steps(2);
        assert!(!h.state().dirty && std::path::Path::new(&format!("{path}.pe.json")).exists());
        let (notes, bumps) = (h.state().notes.clone(), h.state().bumps.clone());
        h.key_press_modifiers(Modifiers::COMMAND, Key::E);
        h.run_steps(2);
        let out = hound::WavReader::open(dir.join("made_edited.wav")).unwrap();
        assert_eq!((out.spec().bits_per_sample, out.spec().sample_rate, out.len()), (24, 48000, 4 * 48000));
        drop(h);
        let h2 = open(&path);
        assert_eq!((&h2.state().notes, &h2.state().bumps), (&notes, &bumps), "the saved project");
        assert_eq!(h2.state().scale, Some(Scale { root: 0, minor: false }), "and its key");
        assert!(h2.state().middle_c3, "the settings read again");
        assert!(h2.state().rendered != h2.state().take.as_ref().unwrap().x, "and rendered");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
