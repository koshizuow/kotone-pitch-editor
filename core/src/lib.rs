//! The pitch editor's core, without audio I/O or a window: a take's pitch track cut into notes, and each note's edits
//! (shift, modulation, drift, gain) as the curves a renderer applies. Ported from the Python prototype (pe/analysis.py,
//! pe/render.py), whose output is the golden data in tests/.
//!
//! Frames are 10 ms (HOP). Pitch is MIDI (fractional), NaN where the take is not voiced.

pub mod psola;
pub mod render;

/// seconds per frame
pub const HOP: f64 = 0.01;
/// a new semitone must last this long to start a note (shorter: a glide or an ornament)
pub const MIN_HOLD: f64 = 0.06;
/// shorter notes are joined to the one before when they touch, else dropped
pub const MIN_NOTE: f64 = 0.05;
/// a note's edits ramp in and out over this at its ends
pub const RAMP: f64 = 0.03;
/// frames: a note's drift is its pitch's mean over this window (about two periods of a 5-7 Hz vibrato); the rest of
/// its movement is its modulation
pub const DRIFT_WIN: usize = 35;
/// a note's gain fades in and out over this at its ends
pub const GAIN_RAMP: f64 = 0.01;
/// a note's start and end (where its pitch comes in and falls away): this long, at most a third of the note each
pub const EDGE: f64 = 0.2;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// first frame and the frame after the last
    pub a: usize,
    pub b: usize,
    /// the note's pitch as sung (MIDI): the median of its steadier middle
    pub pitch: f64,
    /// the edits: cents; modulation and drift as factors (1 as sung, 0 flat, 2 twice); gain in dB
    pub shift: f64,
    pub modulation: f64,
    pub drift: f64,
    pub gain: f64,
    /// the pitch's movement (drift and modulation) at its start and at its end, over EDGE, as factors on top of the
    /// others: 0 takes out a scoop into the note or a fall out of it, 1 as sung
    pub start: f64,
    pub end: f64,
}

impl Note {
    pub fn new(a: usize, b: usize, pitch: f64) -> Note {
        Note { a, b, pitch, shift: 0.0, modulation: 1.0, drift: 1.0, gain: 0.0, start: 1.0, end: 1.0 }
    }

    /// whether the pitch is edited (the gain needs no resynthesis)
    pub fn pitch_edited(&self) -> bool {
        self.shift != 0.0 || self.modulation != 1.0 || self.drift != 1.0 || self.start != 1.0 || self.end != 1.0
    }

    /// the factor on the pitch's movement at frame `i` of the note (of `len`): `start` over the first half of EDGE,
    /// `end` over the last, 1 from EDGE in (a half cosine between: a scoop lasts most of EDGE)
    pub fn ends_at(&self, i: usize, len: usize) -> f64 {
        let edge = ((EDGE / HOP) as usize).min(len / 3);
        if edge == 0 {
            return 1.0;
        }
        let ease = |f: f64, u: f64| f + (1.0 - f) * (0.5 - 0.5 * (std::f64::consts::PI * (2.0 * u - 1.0).clamp(0.0, 1.0)).cos());
        let mut e = 1.0;
        if i < edge {
            e *= ease(self.start, i as f64 / edge as f64);
        }
        if i + edge >= len {
            e *= ease(self.end, (len - 1 - i) as f64 / edge as f64);
        }
        e
    }
}

/// Hz (0 or less: unvoiced) to MIDI (NaN unvoiced)
pub fn to_midi(f0: &[f64]) -> Vec<f64> {
    f0.iter().map(|&f| if f > 0.0 { 69.0 + 12.0 * (f / 440.0).log2() } else { f64::NAN }).collect()
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

/// The notes' frame ranges: each voiced run cut where the pitch moves to another semitone and stays there MIN_HOLD
pub fn segment(midi: &[f64]) -> Vec<(usize, usize)> {
    let n = midi.len();
    // the nearest semitone per frame (-1 unvoiced), through a median of 5 (the edges mirrored)
    let raw: Vec<i64> = midi.iter().map(|&m| if m.is_finite() { m.round_ties_even() as i64 } else { -1 }).collect();
    let at = |i: i64| -> i64 {
        let j = if i < 0 { -i - 1 } else if i >= n as i64 { 2 * n as i64 - i - 1 } else { i };
        raw[j.clamp(0, n as i64 - 1) as usize]
    };
    let q: Vec<i64> = (0..n as i64)
        .map(|i| {
            let mut w = [at(i - 2), at(i - 1), at(i), at(i + 1), at(i + 2)];
            w.sort();
            w[2]
        })
        .collect();
    let hold = (MIN_HOLD / HOP) as usize;
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < n {
        if q[i] < 0 {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < n && q[j] >= 0 {
            j += 1;
        }
        let (mut a, mut cur, mut k) = (i, q[i], i);
        while k < j {
            if q[k] != cur {
                let mut m = k;
                while m < j && q[m] == q[k] {
                    m += 1;
                }
                if m - k >= hold {
                    out.push((a, k));
                    a = k;
                    cur = q[k];
                }
                k = m;
            } else {
                k += 1;
            }
        }
        out.push((a, j));
        i = j;
    }
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (a, b) in out {
        match merged.last_mut() {
            Some(last) if ((b - a) as f64) * HOP < MIN_NOTE && last.1 == a => last.1 = b,
            _ => merged.push((a, b)),
        }
    }
    merged.into_iter().filter(|&(a, b)| ((b - a) as f64) * HOP >= MIN_NOTE).collect()
}

/// A note's pitch: the median of its middle (after the first 30 %, the attack's scoop), then of the frames within
/// 50 cents of that
pub fn note_pitch(midi: &[f64], a: usize, b: usize) -> f64 {
    let from = a + (0.3 * (b - a) as f64) as usize;
    let mut seg: Vec<f64> = midi[from..b].iter().copied().filter(|v| v.is_finite()).collect();
    if seg.len() < 3 {
        seg = midi[a..b].iter().copied().filter(|v| v.is_finite()).collect();
    }
    let c = median(&mut seg.clone());
    let mut near: Vec<f64> = seg.iter().copied().filter(|v| (v - c).abs() < 0.5).collect();
    if near.len() >= 3 { median(&mut near) } else { median(&mut seg) }
}

/// The notes of a pitch track
pub fn notes(midi: &[f64]) -> Vec<Note> {
    segment(midi).into_iter().map(|(a, b)| Note::new(a, b, note_pitch(midi, a, b))).collect()
}

/// A note's movement round its pitch (semitones per frame a..b, 0 where unvoiced) as (drift, modulation): the mean
/// over DRIFT_WIN frames (those inside the note and voiced), and the rest
pub fn split(midi: &[f64], a: usize, b: usize, pitch: f64) -> (Vec<f64>, Vec<f64>) {
    let n = b - a;
    let h = DRIFT_WIN / 2;
    let (mut cs, mut cv) = (vec![0.0f64; n + 1], vec![0.0f64; n + 1]);
    for i in 0..n {
        let m = midi[a + i];
        let v = m.is_finite();
        cs[i + 1] = cs[i] + if v { m - pitch } else { 0.0 };
        cv[i + 1] = cv[i] + if v { 1.0 } else { 0.0 };
    }
    let (mut drift, mut modulation) = (vec![0.0; n], vec![0.0; n]);
    for i in 0..n {
        let m = midi[a + i];
        if !m.is_finite() {
            continue;
        }
        let (lo, hi) = (i.saturating_sub(h), (i + h + 1).min(n));
        drift[i] = (cs[hi] - cs[lo]) / (cv[hi] - cv[lo]).max(1e-9);
        modulation[i] = m - pitch - drift[i];
    }
    (drift, modulation)
}

/// Cents per frame: each pitch-edited note's shift, plus its modulation and drift scaled (and at its start and end
/// by `start` and `end`), ramped over RAMP at its ends
pub fn offsets(notes: &[Note], midi: &[f64]) -> Vec<f64> {
    let n = midi.len();
    let mut off = vec![0.0; n];
    let rr = (RAMP / HOP) as usize;
    for nt in notes {
        let (a, b) = (nt.a, nt.b.min(n));
        if !nt.pitch_edited() || b <= a {
            continue;
        }
        let len = b - a;
        let k = rr.min(len / 2);
        let parts = (nt.modulation != 1.0 || nt.drift != 1.0 || nt.start != 1.0 || nt.end != 1.0).then(|| split(midi, a, b, nt.pitch));
        for i in 0..len {
            let mut shape: f64 = 1.0;
            if k > 0 {
                if i < k {
                    shape = (i + 1) as f64 / k as f64;
                }
                if i >= len - k {
                    shape = shape.min((len - i) as f64 / k as f64);
                }
            }
            let mut c = nt.shift;
            if let Some((drift, modulation)) = &parts {
                let e = nt.ends_at(i, len);
                c += 100.0 * ((nt.modulation * e - 1.0) * modulation[i] + (nt.drift * e - 1.0) * drift[i]);
            }
            off[a + i] += c * shape;
        }
    }
    off
}

/// a frame as a sample index at `rate`
pub fn frame_sample(frame: usize, rate: u32) -> usize {
    (frame as f64 * HOP * rate as f64) as usize
}

/// The gain (linear) per sample over s0..s1 at `rate`: each note's dB, ramped over GAIN_RAMP at its ends
pub fn gain_curve(notes: &[Note], rate: u32, s0: usize, s1: usize) -> Vec<f64> {
    let mut db = vec![0.0; s1 - s0];
    let r = ((GAIN_RAMP * rate as f64) as usize).max(1) as f64;
    for nt in notes.iter().filter(|n| n.gain != 0.0) {
        let (a, b) = (frame_sample(nt.a, rate), frame_sample(nt.b, rate));
        for i in a.max(s0)..b.min(s1) {
            let shape = (((i - a + 1) as f64) / r).min((b - i) as f64 / r).min(1.0);
            db[i - s0] += nt.gain * shape;
        }
    }
    db.into_iter().map(|g| 10f64.powf(g / 20.0)).collect()
}

/// A soft push on the pitch (the sixth tool): `cents` at frame `at`, falling away to both sides as a Gaussian of
/// `sigma` frames, nothing beyond 3 sigma. Added to the notes' offsets, so the take's own movement stays.
#[derive(Clone, Debug, PartialEq)]
pub struct Bump {
    pub at: f64,
    pub sigma: f64,
    pub cents: f64,
}

impl Bump {
    /// the frames it reaches: first and the one after the last
    pub fn span(&self, frames: usize) -> (usize, usize) {
        (((self.at - 3.0 * self.sigma).floor().max(0.0)) as usize, (((self.at + 3.0 * self.sigma).ceil() + 1.0).max(0.0) as usize).min(frames))
    }

    /// cents at frame `f`: the Gaussian lowered so it is exactly 0 at 3 sigma (no step where it ends)
    pub fn at_frame(&self, f: f64) -> f64 {
        let u = (f - self.at) / self.sigma.max(1e-6);
        if u.abs() >= 3.0 {
            return 0.0;
        }
        let edge = (-4.5f64).exp();
        self.cents * ((-0.5 * u * u).exp() - edge) / (1.0 - edge)
    }
}

/// The notes' offsets plus the bumps' (on voiced frames only)
pub fn offsets_with(notes: &[Note], bumps: &[Bump], midi: &[f64]) -> Vec<f64> {
    let mut off = offsets(notes, midi);
    for b in bumps.iter().filter(|b| b.cents != 0.0) {
        let (lo, hi) = b.span(midi.len());
        for f in lo..hi {
            if midi[f].is_finite() {
                off[f] += b.at_frame(f as f64);
            }
        }
    }
    off
}

/// The frame inside a note where it is best cut by itself: where its pitch (median of 3) steps most between
/// neighbouring frames, if that step is at least half a semitone; else its middle. None if the note is under 4 frames.
pub fn cut_point(midi: &[f64], n: &Note) -> Option<usize> {
    if n.b - n.a < 4 {
        return None;
    }
    let (mut best, mut at) = (0.0, (n.a + n.b) / 2);
    for i in n.a + 2..n.b - 1 {
        let (p, q) = (midi[i - 1], midi[i]);
        if p.is_finite() && q.is_finite() && (q - p).abs() > best {
            best = (q - p).abs();
            at = i;
        }
    }
    Some(if best >= 0.5 { at } else { (n.a + n.b) / 2 })
}

/// A note cut at frame `at` (inside it, at least 2 frames from each end) into two that keep its edits (the start's
/// on the first, the end's on the second); each part's pitch is its own. None when `at` does not fit.
pub fn split_note(midi: &[f64], n: &Note, at: usize) -> Option<(Note, Note)> {
    if at < n.a + 2 || at + 2 > n.b {
        return None;
    }
    let part = |a: usize, b: usize| {
        let has = midi[a..b].iter().any(|v| v.is_finite());
        Note { a, b, pitch: if has { note_pitch(midi, a, b) } else { n.pitch }, ..n.clone() }
    };
    let (first, second) = (part(n.a, at), part(at, n.b));
    Some((Note { end: 1.0, ..first }, Note { start: 1.0, ..second }))
}

/// Two notes that touch (the first ends where the second starts) as one, with the first's edits (and the second's end)
pub fn merge_notes(midi: &[f64], first: &Note, second: &Note) -> Option<Note> {
    (first.b == second.a).then(|| Note { a: first.a, b: second.b, pitch: note_pitch(midi, first.a, second.b), end: second.end, ..first.clone() })
}

/// A key chosen by hand for snapping (never guessed from the take): its tonic (0 = C) and major or (natural) minor
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub root: u8,
    pub minor: bool,
}

impl Scale {
    const MAJOR: [i64; 7] = [0, 2, 4, 5, 7, 9, 11];
    const MINOR: [i64; 7] = [0, 2, 3, 5, 7, 8, 10];

    /// whether this MIDI note (an integer) is in the scale
    pub fn contains(&self, m: i64) -> bool {
        let steps = if self.minor { &Self::MINOR } else { &Self::MAJOR };
        steps.contains(&(m - self.root as i64).rem_euclid(12))
    }

    /// the scale note nearest a pitch (MIDI, fractional); halfway between two, the lower
    pub fn nearest(&self, x: f64) -> f64 {
        let c = x.round() as i64;
        (c - 2..=c + 2).filter(|&m| self.contains(m)).map(|m| m as f64).min_by(|a, b| ((a - x).abs(), *a).partial_cmp(&((b - x).abs(), *b)).unwrap()).unwrap()
    }

    /// the next scale note strictly above (dir 1) or below (dir -1) a pitch
    pub fn step(&self, x: f64, dir: i64) -> f64 {
        let mut m = if dir > 0 { (x + 1e-6).floor() as i64 + 1 } else { (x - 1e-6).ceil() as i64 - 1 };
        while !self.contains(m) {
            m += dir;
        }
        m as f64
    }

    /// as written in the project and shown: "C major", "A minor"
    pub fn name(&self) -> String {
        format!("{} {}", ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"][self.root as usize % 12], if self.minor { "minor" } else { "major" })
    }

    pub fn parse(s: &str) -> Option<Scale> {
        let (r, m) = s.split_once(' ')?;
        let root = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"].iter().position(|n| *n == r)? as u8;
        Some(Scale { root, minor: match m { "minor" => true, "major" => false, _ => return None } })
    }
}
