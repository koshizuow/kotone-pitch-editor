//! The standalone window:
//!
//!     kotone TAKE.wav [MODEL_DIR]
//!
//! MODEL_DIR (or PE_MODELS; else the first with the model of: `kotone-models` or `models` beside the program, the
//! user's data folder: ~/.local/share/kotone/models, %LOCALAPPDATA%\kotone\models, as the plug-in) holds
//! rmvpe.ncnn.param / .bin.
//! PE_SHOT=FILE: once the take shows, the window's pixels to FILE (a line `PE1 w h`, then RGBA) and quit;
//! PE_DEMO=SECONDS: the note there up a semitone and selected (both for the tests).
use kotone::{audio, App, Output, Source};
use std::sync::Arc;

/// the first folder with the model: `kotone-models` or `models` beside the program, then the user's data folder (also
/// when none has it: where the install notes put it)
fn models_dir() -> String {
    let env = |k: &str| std::env::var_os(k).map(std::path::PathBuf::from);
    let mut tries: Vec<std::path::PathBuf> = Vec::new();
    if let Some(d) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        tries.push(d.join("kotone-models"));
        tries.push(d.join("models"));
    }
    let data = if cfg!(windows) { env("LOCALAPPDATA") } else { env("XDG_DATA_HOME").or_else(|| env("HOME").map(|h| h.join(".local/share"))) };
    if let Some(d) = data {
        tries.push(d.join("kotone").join("models"));
    }
    tries.iter().find(|d| d.join("rmvpe.ncnn.param").exists()).or(tries.last()).map(|d| d.to_string_lossy().into_owned()).unwrap_or_else(|| "models".into())
}

/// the system's default output through cpal
struct Device(audio::Player);

impl Output for Device {
    fn play(&self, buf: Arc<Vec<f32>>, rate: u32, from: f64) {
        self.0.play(buf, rate, from)
    }
    fn swap(&self, buf: Arc<Vec<f32>>) {
        self.0.swap(buf)
    }
    fn stop(&self) {
        self.0.stop()
    }
    fn state(&self) -> (bool, f64) {
        self.0.state()
    }
    fn cue(&self, sound: Arc<Vec<f32>>, rate: u32) {
        self.0.cue(&sound, rate)
    }
    fn describe(&self) -> String {
        format!("{}（{} Hz）", self.0.device_name, self.0.device_rate)
    }
}

fn main() -> eframe::Result {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 2 {
        eprintln!("kotone TAKE.wav [MODEL_DIR]");
        std::process::exit(2);
    }
    let models = a.get(2).cloned().or_else(|| std::env::var("PE_MODELS").ok()).unwrap_or_else(models_dir);
    let path = a[1].clone();
    let opt = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 720.0]).with_title("Kotone"), ..Default::default() };
    eframe::run_native(
        "kotone",
        opt,
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, Source::File(path), models, Box::new(|| audio::Player::new().map(|p| Box::new(Device(p)) as Box<dyn Output>)), None)))),
    )
}
