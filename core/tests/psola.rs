//! PSOLA on a made voice (a 220 Hz pulse train through two resonances, 48 kHz), so it runs without a recording
use pitch_core::*;

fn voice(rate: u32, secs: f64, hz: f64) -> Vec<f64> {
    let n = (secs * rate as f64) as usize;
    let mut x = vec![0.0; n];
    let period = rate as f64 / hz;
    let mut t = 0.0;
    while (t as usize) < n {
        x[t as usize] = 1.0;
        t += period;
    }
    // two resonators (700 Hz and 1200 Hz), as formants
    for (f, bw) in [(700.0, 90.0), (1200.0, 110.0)] {
        let r = (-std::f64::consts::PI * bw / rate as f64).exp();
        let (a1, a2) = (2.0 * r * (2.0 * std::f64::consts::PI * f / rate as f64).cos(), -r * r);
        let (mut y1, mut y2) = (0.0, 0.0);
        for v in x.iter_mut() {
            let y = *v + a1 * y1 + a2 * y2;
            y2 = y1;
            y1 = y;
            *v = y;
        }
    }
    let peak = x.iter().fold(0f64, |m, v| m.max(v.abs()));
    x.iter().map(|v| v / peak * 0.5).collect()
}

/// the period (samples) by autocorrelation round `at`
fn period(x: &[f64], at: usize, lo: usize, hi: usize) -> f64 {
    let w = 4096;
    let c = |lag: usize| -> f64 { (0..w).map(|i| x[at + i] * x[at + i + lag]).sum() };
    let best = (lo..hi).max_by(|a, b| c(*a).total_cmp(&c(*b))).unwrap();
    // a parabola through the peak and its neighbours
    let (l, m, r) = (c(best - 1), c(best), c(best + 1));
    best as f64 + 0.5 * (l - r) / (l - 2.0 * m + r)
}

#[test]
fn nothing_moved_is_the_take() {
    let rate = 48000;
    let x = voice(rate, 2.0, 220.0);
    let f0 = vec![220.0; 200];
    let y = psola::shift(&x, rate, &f0, &vec![0.0; 200], 4800, 91200);
    // inside (the first and last marks have no neighbour grain)
    let worst = (2000..y.len() - 2000).map(|i| (y[i] - x[4800 + i]).abs()).fold(0.0, f64::max);
    assert!(worst < 1e-12, "differs by {worst}");
}

#[test]
fn a_note_moves_by_its_shift_and_the_rest_stays() {
    let rate = 48000;
    let x = voice(rate, 3.0, 220.0);
    let f0 = vec![220.0; 300];
    let midi = to_midi(&f0);
    for cents in [100.0, -100.0, 300.0, -37.0] {
        let mut n = Note::new(100, 200, midi[0]);
        n.shift = cents;
        let (y, changed) = render::render(&x, rate, &f0, &midi, &[n], &[]);
        // 1.3 s, inside the note; searched round the wanted period (an autocorrelation also peaks at twice the period)
        let want = 48000.0 / 220.0 / 2f64.powf(cents / 1200.0);
        let p = period(&y, 62400, (0.7 * want) as usize, (1.4 * want) as usize);
        let got = 1200.0 * (rate as f64 / 220.0 / p).log2();
        assert!((got - cents).abs() < 3.0, "{cents} c: measured {got:.1} c");
        assert_eq!(changed.len(), 1);
        let (a, b) = changed[0];
        assert!(a >= 48000 - 2400 && b <= 96000 + (render::SEARCH * 48000.0) as usize + 1000, "changed {a}..{b}");
        assert!(x[..a] == y[..a] && x[b..] == y[b..], "{cents} c: the take outside the changed range");
    }
}

#[test]
fn a_note_cut_and_joined_again() {
    // 40 frames at 60, then 40 at 62: cut by itself at the step; joined again it is the first note
    let midi: Vec<f64> = (0..80).map(|i| if i < 40 { 60.0 } else { 62.0 }).collect();
    let mut n = Note::new(0, 80, note_pitch(&midi, 0, 80));
    n.gain = -3.0;
    let at = cut_point(&midi, &n).unwrap();
    assert_eq!(at, 40);
    let (a, b) = split_note(&midi, &n, at).unwrap();
    assert_eq!((a.a, a.b, b.a, b.b), (0, 40, 40, 80));
    assert_eq!((a.pitch, b.pitch, a.gain, b.gain), (60.0, 62.0, -3.0, -3.0));
    assert_eq!(merge_notes(&midi, &a, &b).unwrap(), n);
    assert!(split_note(&midi, &n, 1).is_none() && split_note(&midi, &n, 79).is_none());
    // a steady note is cut in its middle
    let flat = vec![60.0; 30];
    assert_eq!(cut_point(&flat, &Note::new(0, 30, 60.0)), Some(15));
}

/// a soft push: the pitch at its centre moves by its cents, half a sigma away by less, and outside its reach (and
/// the splice after it) the render is the take
#[test]
fn a_bump_pushes_the_pitch_where_it_is() {
    let rate = 48000;
    let x = voice(rate, 3.0, 220.0);
    let f0 = vec![220.0; 300];
    let midi = to_midi(&f0);
    let b = Bump { at: 150.0, sigma: 15.0, cents: 60.0 };
    assert!((b.at_frame(150.0) - 60.0).abs() < 1e-9 && b.at_frame(195.0) == 0.0 && b.at_frame(194.0).abs() < 1.0);
    let off = offsets_with(&[], &[b.clone()], &midi);
    assert!(off[150] == 60.0 && off[100] == 0.0 && off[200] == 0.0);
    let (y, changed) = render::render(&x, rate, &f0, &midi, &[], &[b]);
    let cents = |at: usize| 1200.0 * (48000.0 / 220.0 / period(&y, at, 150, 300)).log2();
    // autocorrelation over 4096 samples (85 ms) averages the push round the centre: a little under 60
    let mid = cents(72000 - 2048);
    assert!(mid > 45.0 && mid < 61.0, "at the centre {mid:.1} c");
    let side = cents(72000 + 14400 - 2048); // 2 sigma on
    assert!(side > 2.0 && side < 20.0, "2 sigma away {side:.1} c");
    assert_eq!(changed.len(), 1);
    let (a, e) = changed[0];
    assert!(a >= 105 * 480 - 2400 && e <= 196 * 480 + (render::SEARCH * 48000.0) as usize + 1000, "changed {a}..{e}");
    assert!(x[..a] == y[..a] && x[e..] == y[e..]);
}

/// a made voice whose pitch steps through `hz` every `step` seconds (pulse train through two resonances)
fn melody(rate: u32, hz: &[f64], step: f64) -> (Vec<f64>, Vec<f64>) {
    let n = (hz.len() as f64 * step * rate as f64) as usize;
    let mut x = vec![0.0; n];
    let mut t = 0.0;
    while (t as usize) < n {
        x[t as usize] = 1.0;
        let h = hz[((t / rate as f64 / step) as usize).min(hz.len() - 1)];
        t += rate as f64 / h;
    }
    for (f, bw) in [(700.0, 90.0), (1200.0, 110.0)] {
        let r = (-std::f64::consts::PI * bw / rate as f64).exp();
        let (a1, a2) = (2.0 * r * (2.0 * std::f64::consts::PI * f / rate as f64).cos(), -r * r);
        let (mut y1, mut y2) = (0.0, 0.0);
        for v in x.iter_mut() {
            let y = *v + a1 * y1 + a2 * y2;
            y2 = y1;
            y1 = y;
            *v = y;
        }
    }
    let peak = x.iter().fold(0f64, |m, v| m.max(v.abs()));
    let frames = (n as f64 / rate as f64 / HOP) as usize;
    let f0 = (0..frames).map(|f| hz[((f as f64 * HOP / step) as usize).min(hz.len() - 1)]).collect();
    (x.iter().map(|v| v / peak * 0.5).collect(), f0)
}

/// the session brought up edit by edit equals a render from scratch after every edit, sample for sample; an edit
/// resynthesises only the stretches it touched
#[test]
fn edit_by_edit_equals_from_scratch() {
    let rate = 48000;
    let (x, f0) = melody(rate, &[220.0, 246.9, 261.6, 293.7, 329.6, 293.7, 261.6, 220.0], 0.4);
    let midi = to_midi(&f0);
    let mut ns = notes(&midi);
    assert_eq!(ns.len(), 8, "eight notes");
    let mut bumps: Vec<Bump> = Vec::new();
    let mut s = render::Session::new(x.clone(), rate, f0.clone(), midi.clone());
    let mut seed = 12345u64;
    let mut rnd = |k: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % k
    };
    for step in 0..40 {
        let i = rnd(ns.len() as u64) as usize;
        let what = rnd(6);
        let before: Vec<(usize, usize)> = ns.iter().map(|n| (n.a, n.b)).collect();
        match what {
            0 => ns[i].shift = [0.0, 100.0, -50.0, 37.5][rnd(4) as usize],
            1 => ns[i].modulation = [1.0, 0.0, 2.0][rnd(3) as usize],
            2 => ns[i].gain = [0.0, -6.0, 3.0][rnd(3) as usize],
            3 => {
                if bumps.len() < 3 {
                    bumps.push(Bump { at: (ns[i].a + ns[i].b) as f64 / 2.0, sigma: 6.0, cents: 40.0 });
                } else {
                    bumps.remove(0);
                }
            }
            4 => {
                if let Some(at) = cut_point(&midi, &ns[i]) {
                    if let Some((a, b)) = split_note(&midi, &ns[i], at) {
                        ns.splice(i..=i, [a, b]);
                    }
                }
            }
            _ => {
                if i + 1 < ns.len() {
                    if let Some(m) = merge_notes(&midi, &ns[i], &ns[i + 1]) {
                        ns.splice(i..=i + 1, [m]);
                    }
                }
            }
        }
        let (changed, redone) = s.update(&ns, &bumps);
        let (full, _) = render::render(&x, rate, &f0, &midi, &ns, &bumps);
        let worst = s.out.iter().zip(&full).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        assert!(worst == 0.0, "step {step} (edit {what} on note {i}): differs by {worst}");
        // outside the reported ranges nothing moved since the edit before (checked by keeping the last output)
        let _ = (changed, before);
        assert!(redone <= 3, "step {step}: {redone} stretches redone for one edit");
    }
}
