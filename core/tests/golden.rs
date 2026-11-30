//! Against the Python prototype's output on a real take (tests/export_golden.py -> tests/golden/lead.json; the file is
//! derived from a private recording and is not in the repository: without it the test says so and passes)
use pitch_core::*;

#[test]
fn the_prototypes_notes_and_curves() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/lead.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        eprintln!("no {path}: skipped");
        return;
    };
    let g: serde_json::Value = serde_json::from_str(&text).unwrap();
    let nums = |v: &serde_json::Value| -> Vec<f64> { v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect() };
    let midi = to_midi(&nums(&g["f0"]));
    assert_eq!(g["drift_win"].as_u64().unwrap() as usize, DRIFT_WIN);
    // the notes: the same frames, the same pitch
    let mut ns = notes(&midi);
    let want = g["notes"].as_array().unwrap();
    assert_eq!(ns.len(), want.len(), "number of notes");
    for (n, w) in ns.iter().zip(want) {
        assert_eq!((n.a as u64, n.b as u64), (w[0].as_u64().unwrap(), w[1].as_u64().unwrap()));
        assert!((n.pitch - w[2].as_f64().unwrap()).abs() < 1e-9, "pitch of the note at {}", n.a);
    }
    // the edits
    for (id, e) in g["edits"].as_object().unwrap() {
        let n = &mut ns[id.parse::<usize>().unwrap()];
        for (k, v) in e.as_object().unwrap() {
            let v = v.as_f64().unwrap();
            match k.as_str() {
                "shift" => n.shift = v,
                "mod" => n.modulation = v,
                "drift" => n.drift = v,
                "gain" => n.gain = v,
                _ => panic!("{k}"),
            }
        }
    }
    let (off, want) = (offsets(&ns, &midi), nums(&g["offsets"]));
    assert_eq!(off.len(), want.len());
    let worst = off.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    assert!(worst < 1e-6, "offsets differ by {worst} cents");
    assert!(want.iter().filter(|v| **v != 0.0).count() > 100, "the golden offsets are not empty");
    let rate = g["rate"].as_u64().unwrap() as u32;
    let (s0, s1) = (g["gain_range"][0].as_u64().unwrap() as usize, g["gain_range"][1].as_u64().unwrap() as usize);
    let (gain, want, step) = (gain_curve(&ns, rate, s0, s1), nums(&g["gain"]), g["gain_step"].as_u64().unwrap() as usize);
    let worst = want.iter().enumerate().map(|(i, w)| (gain[i * step] - w).abs()).fold(0.0, f64::max);
    assert!(worst < 1e-9, "gain differs by {worst}");
    assert!(want.iter().any(|v| (v - 1.0).abs() > 0.1), "the golden gain is not flat");
}

/// a note shorter than the drift window can be edited (the prototype's first version could not)
#[test]
fn a_short_note_can_be_flattened() {
    let midi: Vec<f64> = (0..20).map(|i| 60.0 + 0.3 * ((i as f64) * 0.9).sin()).collect();
    let mut n = Note::new(0, 20, 60.0);
    n.modulation = 0.0;
    n.drift = 0.0;
    let off = offsets(&[n], &midi);
    // in the middle (outside the ramps) the offset cancels the movement: the pitch lands on 60
    for i in 4..16 {
        assert!((midi[i] + off[i] / 100.0 - 60.0).abs() < 1e-9, "frame {i}");
    }
}
