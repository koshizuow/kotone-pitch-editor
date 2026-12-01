//! The standalone window:
//!
//!     pitch-editor TAKE.wav [MODEL_DIR]
//!
//! MODEL_DIR (or PE_MODELS; else `models` beside the program) holds rmvpe.ncnn.param / .bin.
//! PE_SHOT=FILE: once the take shows, the window's pixels to FILE (a line `PE1 w h`, then RGBA) and quit;
//! PE_DEMO=SECONDS: the note there up a semitone and selected (both for the tests).
use pitch_editor::{audio, App, Output, Source};
use std::sync::Arc;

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
    fn cue(&self, midi: f64) {
        self.0.cue(midi)
    }
    fn describe(&self) -> String {
        format!("{}（{} Hz）", self.0.device_name, self.0.device_rate)
    }
}

fn main() -> eframe::Result {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 2 {
        eprintln!("pitch-editor TAKE.wav [MODEL_DIR]");
        std::process::exit(2);
    }
    let beside = || std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("models").to_string_lossy().into_owned())).unwrap_or_else(|| "models".into());
    let models = a.get(2).cloned().or_else(|| std::env::var("PE_MODELS").ok()).unwrap_or_else(beside);
    let path = a[1].clone();
    let opt = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 720.0]).with_title("修音編輯器"), ..Default::default() };
    eframe::run_native(
        "pitch-editor",
        opt,
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, Source::File(path), models, Box::new(|| audio::Player::new().map(|p| Box::new(Device(p)) as Box<dyn Output>)), None)))),
    )
}
