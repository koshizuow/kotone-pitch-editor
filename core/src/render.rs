//! The notes' edits and the bumps applied to a take: each stretch of touching pitch-edited notes (or a bump's reach) through PSOLA with CONTEXT round
//! it, spliced back where it has to be (entering is exact: nothing is moved before the first note; leaving, the
//! output is the take a part of a period off, so the splice is put where the two agree best within SEARCH, with a
//! short crossfade); then each note's gain. Everything else is the take, sample for sample.
use crate::{frame_sample, gain_curve, offsets_with, psola, Bump, Note, HOP};

pub const CONTEXT: f64 = 0.4;
pub const SEARCH: f64 = 0.08;
const FADE: f64 = 0.01;

/// The rendered take and the sample ranges that differ from it through pitch edits
pub fn render(x: &[f64], rate: u32, f0: &[f64], midi: &[f64], notes: &[Note], bumps: &[Bump]) -> (Vec<f64>, Vec<(usize, usize)>) {
    let off = offsets_with(notes, bumps, midi);
    let mut out = x.to_vec();
    let r = rate as f64;
    let mut spans: Vec<(usize, usize)> = Vec::new();
    // the stretches to resynthesise: the pitch-edited notes and the bumps' reach, in frames
    let mut edited: Vec<(usize, usize)> = notes.iter().filter(|n| n.pitch_edited()).map(|n| (n.a, n.b)).collect();
    edited.extend(bumps.iter().filter(|b| b.cents != 0.0).map(|b| b.span(midi.len())).filter(|(a, b)| b > a));
    edited.sort();
    for (a, b) in edited {
        let (fa, fb) = (frame_sample(a, rate), frame_sample(b, rate).min(x.len()));
        match spans.last_mut() {
            Some(last) if fa <= last.1 + (0.02 * r) as usize => last.1 = last.1.max(fb),
            _ => spans.push((fa, fb)),
        }
    }
    let w = (FADE * r) as usize;
    let mut changed = Vec::new();
    for (fa, fb) in spans {
        let (s0, s1) = (fa.saturating_sub((CONTEXT * r) as usize), (fb + (CONTEXT * r) as usize).min(x.len()));
        let y = psola::shift(x, rate, f0, &off, s0, s1);
        // in: where the output still is the take (the last such sample before the note, searched back from its start)
        let mut i0 = fa.min(s1 - 1);
        while i0 > s0 && (y[i0 - s0] - x[i0]).abs() > 1e-12 {
            i0 -= 1;
        }
        // out: the best agreement after the note
        let (lo, hi) = (fb, (fb + (SEARCH * r) as usize).min(s1.saturating_sub(w)));
        let (mut best, mut i1) = (f64::MAX, lo.min(s1.saturating_sub(w)));
        let mut i = lo;
        while i < hi {
            let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
            for k in 0..w {
                let (u, v) = (x[i + k], y[i + k - s0]);
                ab += u * v;
                aa += u * u;
                bb += v * v;
            }
            let c = if aa * bb > 0.0 { ab / (aa * bb).sqrt() } else { 1.0 };
            let cost = (1.0 - c) * (aa / w as f64).sqrt() + 1e-9 * (i - lo) as f64;
            if cost < best {
                best = cost;
                i1 = i;
            }
            i += (0.001 * r) as usize;
        }
        if i1 <= i0 + w {
            continue;
        }
        out[i0..i1].copy_from_slice(&y[i0 - s0..i1 - s0]);
        for k in 0..w {
            let t = k as f64 / w as f64;
            out[i1 + k] = y[i1 + k - s0] * (1.0 - t) + x[i1 + k] * t;
        }
        changed.push((i0, i1 + w));
    }
    // the gains
    for n in notes.iter().filter(|n| n.gain != 0.0) {
        let pad = (crate::GAIN_RAMP * r) as usize;
        let (s0, s1) = (frame_sample(n.a, rate).saturating_sub(pad), (frame_sample(n.b, rate) + pad).min(x.len()));
        let g = gain_curve(std::slice::from_ref(n), rate, s0, s1);
        for (o, g) in out[s0..s1].iter_mut().zip(g) {
            *o *= g;
        }
    }
    let _ = HOP;
    (out, changed)
}
