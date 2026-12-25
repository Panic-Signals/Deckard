use super::{Distortion, Effect};

#[test]
fn mulholland_filters_settle_after_a_hit() {
    for feedback in [0.0, 0.25] {
        let mut fx = Distortion::new(48_000.0);
        fx.set(&[("feedback".into(), feedback)]);
        let mut l = vec![0.0; 144_000];
        l[0] = 0.8;
        let mut r = l.clone();
        for (left, right) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
            fx.process(left, right);
            assert!(fx.mh.fbv.iter().all(|x| !x.is_subnormal()), "denormal in the feedback delay at {feedback}");
        }
        assert!(l[1..1024].iter().any(|x| x.abs() > 1e-5), "missing tail");

        // The gate can already sound silent while the filters still process denormals.
        let m = &fx.mh;
        for state in [m.s1, m.s2, m.hp1, m.hp2, m.pre, m.de, m.by1[0], m.by1[1], m.by2[0], m.by2[1]] {
            assert_eq!(state, [0.0; 4], "feedback {feedback}");
        }
        assert_eq!(m.fbv, [0.0; 2]);
    }
}

#[test]
fn mulholland_full_feedback_keeps_ringing_without_input() {
    let mut fx = Distortion::new(48_000.0);
    fx.set(&[("feedback".into(), 1.0), ("gate".into(), 0.0)]);
    let mut l = vec![0.0; 48_000];
    l[0] = 0.8;
    let mut r = l.clone();
    fx.process(&mut l, &mut r);
    assert!(l[47_000..].iter().any(|x| x.abs() > 0.01));
}
