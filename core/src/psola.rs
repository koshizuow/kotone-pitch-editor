//! TD-PSOLA: the pitch of a stretch of voice moved by an offset curve, the formants kept.
//!
//! Pitch marks: one per period through each voiced run, from the take's own f0 track (the same one the notes come
//! from, so the editor and the resynthesis agree on where the periods are): from a peak in the run's middle, each
//! next mark where the waveform one period on correlates best with the waveform here. Unvoiced stretches get marks
//! every 5 ms. Each mark's grain is the take under a window rising from the mark before and falling to the mark
//! after (two Hann halves: the grains of unmoved marks add up to the take exactly).
//!
//! Synthesis: marks laid at the local period divided by the pitch ratio; each takes the grain of the nearest
//! analysis mark, read with cubic interpolation when its place falls between samples; the sum is divided by the sum
//! of the windows. While nothing is moved the synthesis marks sit on the analysis marks and the output is the take,
//! sample for sample; after a moved stretch they are in general off by a part of a period (the output is the take
//! shifted by that), which the renderer takes up when it splices back into the take.
use crate::HOP;

const UNVOICED_STEP: f64 = 0.005;

/// f0 (Hz, 0 unvoiced, per frame) at sample `i`: linear between voiced frames, the nearer one at a run's edge
fn f0_at(f0: &[f64], rate: f64, i: f64) -> f64 {
    let p = i / rate / HOP;
    let k = (p.floor() as usize).min(f0.len().saturating_sub(1));
    let (a, b) = (f0[k], f0[(k + 1).min(f0.len() - 1)]);
    if a > 0.0 && b > 0.0 { a + (b - a) * (p - k as f64) } else if a > 0.0 { a } else { 0.0 }
}

/// The pitch marks (sample positions, ascending) of x[s0..s1]
pub fn marks(x: &[f64], rate: u32, f0: &[f64], s0: usize, s1: usize) -> Vec<usize> {
    let r = rate as f64;
    let hop = (HOP * r) as usize;
    let voiced = |i: usize| f0.get(i / hop).is_some_and(|f| *f > 0.0);
    let mut out: Vec<usize> = Vec::new();
    let mut i = s0;
    while i < s1 {
        if !voiced(i) {
            let mut j = i;
            while j < s1 && !voiced(j) {
                j += 1;
            }
            let step = (UNVOICED_STEP * r) as usize;
            let mut m = i;
            while m < j {
                out.push(m);
                m += step;
            }
            i = j;
            continue;
        }
        let mut j = i;
        while j < s1 && voiced(j) {
            j += 1;
        }
        // the voiced run i..j: from the highest sample within a period of its middle, forwards and backwards
        let mid = (i + j) / 2;
        let t_mid = (r / f0_at(f0, r, mid as f64).max(1.0)) as usize;
        let (lo, hi) = (mid.saturating_sub(t_mid).max(i), (mid + t_mid).min(j - 1));
        let start = (lo..=hi).max_by(|a, b| x[*a].total_cmp(&x[*b])).unwrap_or(mid);
        let next = |m: usize, forward: bool| -> Option<usize> {
            let f = f0_at(f0, r, m as f64);
            if f <= 0.0 {
                return None;
            }
            let t = r / f;
            let half = (t / 2.0) as isize;
            let (mut best, mut best_c) = (None, f64::MIN);
            let (d0, d1) = ((0.8 * t) as isize, (1.2 * t).ceil() as isize);
            for d in d0..=d1 {
                let c = m as isize + if forward { d } else { -d };
                if c - half < s0.max(i.saturating_sub(half as usize)) as isize || c + half >= s1.min(j + half as usize) as isize || c - half < 0 {
                    continue;
                }
                if m as isize - half < 0 || m as isize + half >= x.len() as isize || c + half >= x.len() as isize {
                    continue;
                }
                let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
                for k in -half..=half {
                    let (u, v) = (x[(m as isize + k) as usize], x[(c + k) as usize]);
                    ab += u * v;
                    aa += u * u;
                    bb += v * v;
                }
                // prefer the expected period among near-equal matches
                let score = ab / (aa * bb).sqrt().max(1e-12) - 0.02 * ((d as f64 - t) / t).abs();
                if score > best_c {
                    best_c = score;
                    best = Some(c as usize);
                }
            }
            best.filter(|c| if forward { *c < j } else { *c >= i })
        };
        let mut run = vec![start];
        let mut m = start;
        while let Some(c) = next(m, true) {
            run.push(c);
            m = c;
        }
        let mut back = Vec::new();
        m = start;
        while let Some(c) = next(m, false) {
            back.push(c);
            m = c;
        }
        back.reverse();
        out.extend(back);
        out.extend(run);
        i = j;
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn read(x: &[f64], p: f64) -> f64 {
    // Catmull-Rom through the four samples round p; exact on a whole sample
    let i = p.floor();
    let f = p - i;
    let i = i as isize;
    let at = |k: isize| x[(i + k).clamp(0, x.len() as isize - 1) as usize];
    if f == 0.0 {
        return at(0);
    }
    let (a, b, c, d) = (at(-1), at(0), at(1), at(2));
    b + 0.5 * f * (c - a + f * (2.0 * a - 5.0 * b + 4.0 * c - d + f * (3.0 * (b - c) + d - a)))
}

/// x[s0..s1] with its pitch moved by `cents` (per frame of the whole take); returns the s1 - s0 samples.
/// `f0`: the take's pitch track (Hz per frame, 0 unvoiced).
pub fn shift(x: &[f64], rate: u32, f0: &[f64], cents: &[f64], s0: usize, s1: usize) -> Vec<f64> {
    let r = rate as f64;
    let mk = marks(x, rate, f0, s0, s1);
    let n = s1 - s0;
    if mk.len() < 3 {
        return x[s0..s1].to_vec();
    }
    let cents_at = |i: f64| -> f64 {
        let p = i / r / HOP;
        let k = (p.floor() as usize).min(cents.len().saturating_sub(1));
        let (a, b) = (cents[k], cents[(k + 1).min(cents.len() - 1)]);
        a + (b - a) * (p - k as f64)
    };
    let (mut y, mut w) = (vec![0.0; n], vec![0.0; n]);
    let mut ts = mk[1] as f64;
    let mut k = 1usize;
    while ts < mk[mk.len() - 2] as f64 {
        // the analysis mark nearest ts
        while k + 1 < mk.len() - 1 && (mk[k + 1] as f64 - ts).abs() < (mk[k] as f64 - ts).abs() {
            k += 1;
        }
        let (a, left, right) = (mk[k] as f64, (mk[k] - mk[k - 1]) as f64, (mk[k + 1] - mk[k]) as f64);
        let d = ts - a; // the grain's move
        let (o0, o1) = (((ts - left).ceil() as isize).max(s0 as isize), ((ts + right).floor() as isize).min(s1 as isize - 1));
        for o in o0..=o1 {
            let u = o as f64 - ts;
            let win = if u < 0.0 { 0.5 + 0.5 * (std::f64::consts::PI * u / left).cos() } else { 0.5 + 0.5 * (std::f64::consts::PI * u / right).cos() };
            y[o as usize - s0] += win * read(x, o as f64 - d);
            w[o as usize - s0] += win;
        }
        let c = cents_at(ts);
        ts += right / 2f64.powf(c / 1200.0);
    }
    for i in 0..n {
        y[i] = if w[i] > 1e-3 { y[i] / w[i] } else { x[s0 + i] };
    }
    y
}
