mod additive_routes {
    use super::*;

    fn cutoff(source: ModSource) -> ModRoute {
        ModRoute::new(source, 0, "Filter", ModParam::Field("cutoff".into()))
    }

    /// Every route is around the knob: written with `mode:add`, read back the same, and a
    /// line from before (a Low/High route, no `mode:add`) reads as one of the same Depth.
    #[test]
    fn routes_round_trip_and_old_low_high_lines_read_around_the_knob() {
        let old = "pitch 2 p:4096 0.25 0.75 70 12 Native Instruments:VST3:FX:1 2\n";
        let r = from_text(old).remove(0);
        assert_eq!((r.module.as_str(), r.depth()), ("Native Instruments:VST3:FX:1 2", 0.5), "Depth = High − Low");
        assert_eq!(to_text(&[r.clone()]), "pitch 2 p:4096 0.25 0.75 70 12 Native Instruments:VST3:FX:1 2 mode:add\n");
        let r = ModRoute { source: ModSource::Slide, ..r };
        assert_eq!(from_text(&to_text(&[r.clone()])), vec![r]);
        let inverted = from_text("lfo3 0 f:cutoff 0.9 0.2 50 2 Filter\n").remove(0);
        assert!((inverted.depth() + 0.7).abs() < 1e-6, "an inverted Low/High route keeps its negative Depth");
    }

    /// Depth is High − Low, set either way, and clamped to −1..1.
    #[test]
    fn depth_goes_negative_and_clamps() {
        let mut r = cutoff(ModSource::Pressure);
        assert_eq!(r.depth(), NEW_DEPTH);
        r.set_depth(-0.4);
        assert_eq!((r.low, r.high, r.depth()), (0.4, 0.0, -0.4));
        r.set_depth(3.0);
        assert_eq!(r.depth(), 1.0);
        r.set_depth(-3.0);
        assert_eq!(r.depth(), -1.0);
    }

    /// Pressure rests at the knob and pushes one way (down with a negative Depth); an LFO
    /// swings half its Depth either side of the knob.
    #[test]
    fn pressure_pushes_from_the_knob_and_an_lfo_swings_around_it() {
        let mut p = cutoff(ModSource::Pressure);
        p.set_depth(-0.5);
        assert!(close(p.contribution(None, 0.0), 0.0), "no pressure: the knob");
        assert!(close(p.contribution(Some(1.0), 0.0), -0.5), "full pressure: half the travel down");
        let mut l = cutoff(ModSource::Lfo(1));
        l.set_depth(0.5);
        assert!(close(l.contribution(Some(0.5), 0.5), 0.0), "at rest: the knob");
        assert!(close(l.contribution(Some(1.0), 0.5), 0.25) && close(l.contribution(Some(0.0), 0.5), -0.25), "±25%");
        assert_eq!((l.depth_text(), p.depth_text()), ("±25%".to_string(), "−50%".to_string()));
        l.set_depth(-0.5);
        assert!(close(l.contribution(Some(1.0), 0.5), -0.25), "inverted");
        assert_eq!(l.depth_text(), "±25% inv");
    }

    #[test]
    fn the_source_is_shaped_before_rest_is_subtracted() {
        let r = ModRoute { curve: 75, low: 0.1, high: 0.7, ..cutoff(ModSource::Lfo(1)) };
        let expected = 0.6 * (pad_touch::shape(0.2, 0.75) as f32 - 0.3);
        assert!(close(r.contribution(Some(0.2), 0.3), expected));
        let inverted = ModRoute { low: r.high, high: r.low, ..r.clone() };
        assert!(close(inverted.contribution(Some(0.2), 0.3), -expected));
        let pitch = ModRoute { source: ModSource::Pitch, ..r };
        assert!(close(pitch.contribution(None, 0.5), 0.0));
        assert!(pitch.contribution(Some(-2.0), 0.5) < 0.0);
        assert!(pitch.contribution(Some(2.0), 0.5) > 0.0);
    }

    #[test]
    fn non_finite_routes_and_sources_are_rejected() {
        let r = cutoff(ModSource::Pressure);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(!r.contribution(Some(bad), 0.0).is_finite());
            assert!(!r.contribution(Some(0.5), bad).is_finite());
            assert!(!ModRoute { low: bad, ..r.clone() }.contribution(Some(0.5), 0.0).is_finite());
        }
        assert!(from_text("pressure 0 f:cutoff NaN 1 50 2 Filter mode:add\npressure 0 f:cutoff 0 inf 50 2 Filter\n").is_empty());
    }
}
