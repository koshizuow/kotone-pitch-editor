//! pe-f0 TAKE.wav MODEL_DIR OUT.f64 [THREADS]: the take's f0 (Hz per 10 ms, 0 unvoiced) as little-endian f64
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut r = hound::WavReader::open(&a[1]).expect("wav");
    let spec = r.spec();
    let ch = spec.channels as usize;
    let all: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().map(|s| s.unwrap()).collect(),
        hound::SampleFormat::Int => {
            let k = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().map(|s| s.unwrap() as f32 * k).collect()
        }
    };
    let mono: Vec<f32> = all.chunks(ch).map(|c| c.iter().sum::<f32>() / ch as f32).collect();
    let threads = a.get(4).and_then(|t| t.parse().ok()).unwrap_or(4);
    let t = std::time::Instant::now();
    let tr = pitch_track::Tracker::load(std::path::Path::new(&a[2]), threads).unwrap();
    let load = t.elapsed().as_secs_f64();
    let t = std::time::Instant::now();
    let f0 = tr.f0(&mono, spec.sample_rate).unwrap();
    eprintln!("{:.1} s at {} Hz: {} frames; load {load:.2} s, f0 {:.2} s ({threads} threads)", mono.len() as f64 / spec.sample_rate as f64, spec.sample_rate, f0.len(), t.elapsed().as_secs_f64());
    std::fs::write(&a[3], f0.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
}
