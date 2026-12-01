//! A plug-in state with an edit, for testing a host's render: the take, its f0, and a project with the longest note
//! up a semitone; also what the render must be (the take rendered with that project, without a window).
//!
//!     cargo run -p pitch-editor-plugin --example make_state -- TAKE.wav F0.f64 OUT.state EXPECTED.f32
use pitch_core::{notes, to_midi};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut r = hound::WavReader::open(&a[1]).expect("wav");
    let spec = r.spec();
    let k = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
    let all: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().map(|s| s.unwrap()).collect(),
        hound::SampleFormat::Int => r.samples::<i32>().map(|s| s.unwrap() as f32 * k).collect(),
    };
    let take: Vec<f32> = all.chunks(spec.channels as usize).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect();
    let f0: Vec<f64> = std::fs::read(&a[2]).unwrap().chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect();
    let mut ns = notes(&to_midi(&f0));
    let i = (0..ns.len()).max_by_key(|&i| ns[i].b - ns[i].a).expect("a note");
    ns[i].shift = 100.0;
    eprintln!("{} notes; note {i} ({}..{} frames, MIDI {:.2}) up a semitone", ns.len(), ns[i].a, ns[i].b, ns[i].pitch);
    let project = pitch_editor::project_json(&ns, &[], None);
    let expected = pitch_editor::render_project(&take, spec.sample_rate, &f0, &project).expect("renders");
    let saved = pitch_editor_plugin::state::Saved { rate: spec.sample_rate, at: 0, take, f0, project };
    std::fs::write(&a[3], saved.to_bytes()).unwrap();
    std::fs::write(&a[4], expected.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
}
