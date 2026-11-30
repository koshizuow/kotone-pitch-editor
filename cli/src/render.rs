//! pe-render TAKE.wav F0.f64 EDITS.json OUT.wav: the take with edits applied (PSOLA in Rust), as 32-bit float.
//! F0.f64: the take's f0 (pe-f0). EDITS.json: [{"t": seconds inside the note, "shift": cents, "mod": 1, "drift": 1,
//! "gain": dB}]. Prints the notes edited and the ranges changed as JSON.
use pitch_core::*;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut rd = hound::WavReader::open(&a[1]).expect("wav");
    let spec = rd.spec();
    let ch = spec.channels as usize;
    let all: Vec<f64> = match spec.sample_format {
        hound::SampleFormat::Float => rd.samples::<f32>().map(|s| s.unwrap() as f64).collect(),
        hound::SampleFormat::Int => {
            let k = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f64;
            rd.samples::<i32>().map(|s| s.unwrap() as f64 * k).collect()
        }
    };
    let x: Vec<f64> = all.chunks(ch).map(|c| c.iter().sum::<f64>() / ch as f64).collect();
    let f0: Vec<f64> = std::fs::read(&a[2]).unwrap().chunks_exact(8).map(|b| f64::from_le_bytes(b.try_into().unwrap())).collect();
    let midi = to_midi(&f0);
    let mut ns = notes(&midi);
    let edits: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&a[3]).unwrap()).unwrap();
    let mut done = Vec::new();
    for e in edits.as_array().unwrap() {
        let fr = (e["t"].as_f64().unwrap() / HOP) as usize;
        let Some(n) = ns.iter_mut().find(|n| n.a <= fr && fr < n.b) else { panic!("no note at {}", e["t"]) };
        n.shift = e["shift"].as_f64().unwrap_or(0.0);
        n.modulation = e["mod"].as_f64().unwrap_or(1.0);
        n.drift = e["drift"].as_f64().unwrap_or(1.0);
        n.gain = e["gain"].as_f64().unwrap_or(0.0);
        done.push(serde_json::json!({"a": n.a, "b": n.b, "pitch": n.pitch, "shift": n.shift, "mod": n.modulation, "drift": n.drift, "gain": n.gain}));
    }
    let t = std::time::Instant::now();
    let (y, changed) = render::render(&x, spec.sample_rate, &f0, &midi, &ns, &[]);
    let secs = t.elapsed().as_secs_f64();
    let mut w = hound::WavWriter::create(&a[4], hound::WavSpec { channels: 1, sample_rate: spec.sample_rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float }).unwrap();
    for v in &y {
        w.write_sample(*v as f32).unwrap();
    }
    w.finalize().unwrap();
    println!("{}", serde_json::json!({"notes": ns.len(), "edited": done, "changed": changed, "render_s": secs}));
}
