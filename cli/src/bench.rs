//! pe-bench TAKE.wav F0.f64: an edit's time with the session (only what changed) against a render from scratch,
//! with 1, 50, 150 and all of a take's voiced notes already edited
use pitch_core::*;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut rd = hound::WavReader::open(&a[1]).unwrap();
    let spec = rd.spec();
    let k = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f64;
    let all: Vec<f64> = match spec.sample_format {
        hound::SampleFormat::Float => rd.samples::<f32>().map(|s| s.unwrap() as f64).collect(),
        hound::SampleFormat::Int => rd.samples::<i32>().map(|s| s.unwrap() as f64 * k).collect(),
    };
    let ch = spec.channels as usize;
    let x: Vec<f64> = all.chunks(ch).map(|c| c.iter().sum::<f64>() / ch as f64).collect();
    let f0: Vec<f64> = std::fs::read(&a[2]).unwrap().chunks_exact(8).map(|b| f64::from_le_bytes(b.try_into().unwrap())).collect();
    let midi = to_midi(&f0);
    let base = notes(&midi);
    for count in [1usize, 50, 150, base.len()] {
        let mut ns = base.clone();
        let step = (base.len() / count).max(1);
        for n in ns.iter_mut().step_by(step).take(count) {
            n.shift = 37.0;
        }
        let mut s = render::Session::new(x.clone(), spec.sample_rate, f0.clone(), midi.clone());
        s.update(&ns, &[]);
        // one more edit: a note in the middle up a semitone
        let i = ns.len() / 2;
        ns[i].shift += 100.0;
        let t = std::time::Instant::now();
        let (changed, redone) = s.update(&ns, &[]);
        let incr = t.elapsed().as_secs_f64() * 1000.0;
        let t = std::time::Instant::now();
        let (full, _) = render::render(&x, spec.sample_rate, &f0, &midi, &ns, &[]);
        let scratch = t.elapsed().as_secs_f64() * 1000.0;
        let same = full == s.out;
        println!("{count:4} notes edited: one more edit {incr:7.1} ms ({redone} stretch, {} ranges) | from scratch {scratch:7.1} ms | same {same}", changed.len());
    }
}
