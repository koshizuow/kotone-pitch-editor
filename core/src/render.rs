//! The notes' edits and the bumps applied to a take: each stretch of touching pitch-edited notes (or a bump's reach)
//! through PSOLA with CONTEXT round it, spliced back where it has to be (entering is exact: nothing is moved before
//! the first note; leaving, the output is the take a part of a period off, so the splice is put where the two agree
//! best within SEARCH, with a short crossfade); then each note's gain. Everything else is the take, sample for sample.
//!
//! `Session` keeps a render and brings it up to date edit by edit: a stretch is resynthesised only when it, or the
//! offsets PSOLA reads round it, changed; a stretch that went away is the take again; the gains are applied again
//! only where they or the audio under them changed. The result equals `render` from scratch, sample for sample (tested).
use crate::{frame_sample, gain_curve, offsets_with, psola, Bump, Note, GAIN_RAMP};

pub const CONTEXT: f64 = 0.4;
pub const SEARCH: f64 = 0.08;
const FADE: f64 = 0.01;

/// The stretches to resynthesise, in samples: the pitch-edited notes and the bumps' reach, joined when they are
/// under 20 ms apart
fn stretches(notes: &[Note], bumps: &[Bump], frames: usize, rate: u32, len: usize) -> Vec<(usize, usize)> {
    let r = rate as f64;
    let mut edited: Vec<(usize, usize)> = notes.iter().filter(|n| n.pitch_edited()).map(|n| (n.a, n.b)).collect();
    edited.extend(bumps.iter().filter(|b| b.cents != 0.0).map(|b| b.span(frames)).filter(|(a, b)| b > a));
    edited.sort();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for (a, b) in edited {
        let (fa, fb) = (frame_sample(a, rate), frame_sample(b, rate).min(len));
        match spans.last_mut() {
            Some(last) if fa <= last.1 + (0.02 * r) as usize => last.1 = last.1.max(fb),
            _ => spans.push((fa, fb)),
        }
    }
    spans
}

/// PSOLA's window round a stretch, in samples
fn window(fa: usize, fb: usize, rate: u32, len: usize) -> (usize, usize) {
    let r = rate as f64;
    (fa.saturating_sub((CONTEXT * r) as usize), (fb + (CONTEXT * r) as usize).min(len))
}

/// The frames whose offsets PSOLA reads for a window (one more each side: it interpolates between frames)
fn frames_of(s0: usize, s1: usize, rate: u32, frames: usize) -> (usize, usize) {
    let k = frame_sample(1, rate).max(1);
    ((s0 / k).saturating_sub(1), (s1 / k + 2).min(frames))
}

/// One stretch resynthesised: where its output starts and the output samples (the crossfade back into the take at
/// the end included); None when it cannot be spliced
fn stretch(x: &[f64], rate: u32, f0: &[f64], off: &[f64], fa: usize, fb: usize) -> Option<(usize, Vec<f64>)> {
    let r = rate as f64;
    let (s0, s1) = window(fa, fb, rate, x.len());
    let y = psola::shift(x, rate, f0, off, s0, s1);
    let w = (FADE * r) as usize;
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
        return None;
    }
    let mut out = y[i0 - s0..i1 - s0].to_vec();
    for k in 0..w {
        let t = k as f64 / w as f64;
        out.push(y[i1 + k - s0] * (1.0 - t) + x[i1 + k] * t);
    }
    Some((i0, out))
}

/// A rendered stretch as kept between edits
#[derive(Clone)]
struct Kept {
    /// the stretch (samples) and the offsets PSOLA read for it (frames lo..)
    fa: usize,
    fb: usize,
    lo: usize,
    off: Vec<f64>,
    /// its output: from `at`, these samples (empty when it could not be spliced)
    at: usize,
    out: Vec<f64>,
}

impl Kept {
    fn range(&self) -> (usize, usize) {
        (self.at, self.at + self.out.len())
    }
}

fn merge(mut r: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    r.retain(|(a, b)| b > a);
    r.sort();
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (a, b) in r {
        match out.last_mut() {
            Some(l) if a <= l.1 => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// A take and its render, kept up to date edit by edit
pub struct Session {
    x: Vec<f64>,
    rate: u32,
    f0: Vec<f64>,
    midi: Vec<f64>,
    /// the take with the pitch edits, and with the gains too (the output)
    p: Vec<f64>,
    pub out: Vec<f64>,
    kept: Vec<Kept>,
    /// the gains as last applied: (first sample, end, dB) per note with a gain
    gains: Vec<(usize, usize, f64)>,
}

impl Session {
    pub fn new(x: Vec<f64>, rate: u32, f0: Vec<f64>, midi: Vec<f64>) -> Session {
        let (p, out) = (x.clone(), x.clone());
        Session { x, rate, f0, midi, p, out, kept: Vec::new(), gains: Vec::new() }
    }

    /// The render brought up to the notes and bumps given; returns the sample ranges of `out` that changed, and how
    /// many stretches went through PSOLA this time
    pub fn update(&mut self, notes: &[Note], bumps: &[Bump]) -> (Vec<(usize, usize)>, usize) {
        let (rate, len, frames) = (self.rate, self.x.len(), self.midi.len());
        let off = offsets_with(notes, bumps, &self.midi);
        let mut want: Vec<Kept> = stretches(notes, bumps, frames, rate, len)
            .into_iter()
            .map(|(fa, fb)| {
                let (s0, s1) = window(fa, fb, rate, len);
                let (lo, hi) = frames_of(s0, s1, rate, frames);
                Kept { fa, fb, lo, off: off[lo..hi].to_vec(), at: 0, out: Vec::new() }
            })
            .collect();
        // the stretches that stay as they were keep their output
        let same = |a: &Kept, b: &Kept| a.fa == b.fa && a.fb == b.fb && a.lo == b.lo && a.off == b.off;
        let mut redone = 0;
        let mut changed: Vec<(usize, usize)> = Vec::new();
        for old in &self.kept {
            if !want.iter().any(|w| same(w, old)) {
                // gone or changed: the take there again
                let (a, b) = old.range();
                self.p[a..b].copy_from_slice(&self.x[a..b]);
                changed.push((a, b));
            }
        }
        for w in want.iter_mut() {
            if let Some(old) = self.kept.iter().find(|o| same(w, o)) {
                (w.at, w.out) = (old.at, old.out.clone());
            } else {
                if let Some((at, out)) = stretch(&self.x, rate, &self.f0, &off, w.fa, w.fb) {
                    (w.at, w.out) = (at, out);
                }
                redone += 1;
                changed.push(w.range());
            }
        }
        // every stretch written again where anything was restored or redone (a neighbour's output can reach into a
        // restored range: written in order, as a full render would)
        let pitch_changed = merge(changed.clone());
        for w in &want {
            let (a, b) = w.range();
            if pitch_changed.iter().any(|&(c, d)| a < d && c < b) {
                self.p[a..b].copy_from_slice(&w.out);
            }
        }
        self.kept = want;
        // the gains: where they changed, and wherever the pitch render changed
        let pad = (GAIN_RAMP * rate as f64) as usize;
        let gains: Vec<(usize, usize, f64)> = notes.iter().filter(|n| n.gain != 0.0).map(|n| (frame_sample(n.a, rate), frame_sample(n.b, rate), n.gain)).collect();
        for g in self.gains.iter().filter(|g| !gains.contains(g)).chain(gains.iter().filter(|g| !self.gains.contains(g))) {
            changed.push((g.0.saturating_sub(pad), (g.1 + pad).min(len)));
        }
        self.gains = gains;
        let changed = merge(changed);
        let gained: Vec<Note> = notes.iter().filter(|n| n.gain != 0.0).cloned().collect();
        for &(a, b) in &changed {
            let g = gain_curve(&gained, rate, a, b);
            for (i, g) in (a..b).zip(g) {
                self.out[i] = self.p[i] * g;
            }
        }
        (changed, redone)
    }
}

/// The rendered take and the sample ranges that differ from it through pitch edits (from scratch)
pub fn render(x: &[f64], rate: u32, f0: &[f64], midi: &[f64], notes: &[Note], bumps: &[Bump]) -> (Vec<f64>, Vec<(usize, usize)>) {
    let mut s = Session::new(x.to_vec(), rate, f0.to_vec(), midi.to_vec());
    s.update(notes, bumps);
    let changed = merge(s.kept.iter().map(|k| k.range()).collect());
    (s.out, changed)
}
