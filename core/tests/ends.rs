//! A note's start and end: the scoop into a note taken out by `start`, its middle and end left as sung; `end` the
//! same at the other end; a cut or joined note keeps them where they belong.
use pitch_core::*;

/// 1 s of a note on C4 (60), its first 150 ms a scoop up from A#3 (58), its last 150 ms a fall to A3 (57); a small
/// vibrato all through
fn take() -> Vec<f64> {
    (0..100)
        .map(|i| {
            let v = 0.15 * (2.0 * std::f64::consts::PI * 5.5 * i as f64 * HOP).sin();
            let ramp = |u: f64| u.clamp(0.0, 1.0);
            60.0 + v - 2.0 * (1.0 - ramp(i as f64 / 15.0)) - 3.0 * ramp((i as f64 - 85.0) / 15.0)
        })
        .collect()
}

#[test]
fn the_start_takes_out_the_scoop_and_leaves_the_rest() {
    let midi = take();
    // (the whole as one note, as a user would join it; the segmenter cuts the scoop off by itself)
    let n = vec![Note::new(0, 100, note_pitch(&midi, 0, 100))];
    assert!((n[0].pitch - 60.0).abs() < 0.1, "{}", n[0].pitch);
    let note = Note { start: 0.0, ..n[0].clone() };
    assert!(note.pitch_edited());
    let off = offsets(&[note.clone()], &midi);
    let edited = |f: usize| midi[f] + off[f] / 100.0;
    // the scoop: within 10 cents of the note's pitch after the 30 ms ramp at the note's very start
    for f in 4..12 {
        assert!((edited(f) - note.pitch).abs() < 0.1, "frame {f}: {} against {}", edited(f), note.pitch);
    }
    // the middle and the end as sung (the start's reach is at most a third of the note)
    for f in 34..100 {
        assert!(off[f].abs() < 1e-9, "frame {f} moved by {}", off[f]);
    }
    // its end the same way
    let off = offsets(&[Note { end: 0.0, ..n[0].clone() }], &midi);
    assert!(off[..66].iter().all(|c| c.abs() < 1e-9));
    let at = 93;
    assert!((midi[at] + off[at] / 100.0 - n[0].pitch).abs() < 0.15, "the fall taken out: {}", midi[at] + off[at] / 100.0);
    // as sung: nothing
    assert!(offsets(&n, &midi).iter().all(|c| *c == 0.0));
}

#[test]
fn a_cut_note_keeps_its_start_on_the_first_part_and_its_end_on_the_second() {
    let midi = take();
    let n = Note { start: 0.2, end: 0.5, ..Note::new(0, 100, note_pitch(&midi, 0, 100)) };
    let (a, b) = split_note(&midi, &n, 50).unwrap();
    assert_eq!((a.start, a.end, b.start, b.end), (0.2, 1.0, 1.0, 0.5));
    let joined = merge_notes(&midi, &a, &b).unwrap();
    assert_eq!((joined.start, joined.end), (0.2, 0.5));
}
