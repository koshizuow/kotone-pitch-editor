use pitch_core::Scale;

#[test]
fn a_key_chosen_by_hand() {
    let c = Scale { root: 0, minor: false };
    let in_c: Vec<i64> = (60..72).filter(|&m| c.contains(m)).collect();
    assert_eq!(in_c, vec![60, 62, 64, 65, 67, 69, 71]);
    // C# (61) lies between C and D: halfway, the lower; a little above, D
    assert_eq!(c.nearest(61.0), 60.0);
    assert_eq!(c.nearest(61.2), 62.0);
    assert_eq!(c.nearest(64.4), 64.0);
    assert_eq!(c.nearest(64.6), 65.0);
    // steps skip what is out of the key, from a note in it or between
    assert_eq!(c.step(64.0, 1), 65.0);
    assert_eq!(c.step(65.0, 1), 67.0);
    assert_eq!(c.step(60.0, -1), 59.0);
    assert_eq!(c.step(61.3, -1), 60.0);
    assert_eq!(c.step(70.0, 1), 71.0);
    // A minor has C major's notes; E minor has F#; low notes too
    let a = Scale { root: 9, minor: true };
    assert!((0..128).all(|m| a.contains(m) == c.contains(m)));
    let e = Scale { root: 4, minor: true };
    assert!(e.contains(66) && !e.contains(65) && e.contains(6) && !e.contains(5));
    for s in [c, a, e, Scale { root: 10, minor: false }] {
        assert_eq!(Scale::parse(&s.name()), Some(s));
    }
    assert_eq!(Scale::parse("H dur"), None);
}
