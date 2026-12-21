//! Unit tests for the Cymbal's Ride engine: stick impact, continuous additive
//! retriggering, Tail diffuse wash, Character splash, Edge/Bell/Tune/Decay/Width/Velocity
//! behavior, choke, silence detection, and sample-rate / block-size invariance.

use super::{Cymbal, defaults};
use crate::synth::Synth;

fn ride_params(overrides: &[(&str, f64)]) -> Vec<(String, f64)> {
    let mut p: Vec<(String, f64)> = defaults().into_iter().map(|(k, v)| (k.into(), v)).collect();
    let set = |p: &mut Vec<(String, f64)>, k: &str, v: f64| {
        if let Some(x) = p.iter_mut().find(|(f, _)| f == k) {
            x.1 = v;
        } else {
            p.push((k.into(), v));
        }
    };
    set(&mut p, "engine", 1.0);
    for &(k, v) in overrides {
        set(&mut p, k, v);
    }
    p
}

fn render_ride(overrides: &[(&str, f64)], notes: &[(f64, i64, i64)], sr: f64, secs: f64) -> (Vec<f32>, Vec<f32>, Cymbal) {
    let mut c = Cymbal::new(sr);
    c.set(&ride_params(overrides));
    let n = (sr * secs) as usize;
    let mut ol = vec![0.0f32; n];
    let mut or = vec![0.0f32; n];
    let mut evs: Vec<(usize, i64, i64)> = notes.iter().map(|&(t, k, v)| ((t * sr).round() as usize, k, v)).collect();
    evs.sort_by_key(|e| e.0);
    let mut ei = 0;
    let mut at = 0;
    while at < n {
        let mut end = (at + 256).min(n);
        if ei < evs.len() && evs[ei].0 > at && evs[ei].0 < end {
            end = evs[ei].0;
        }
        while ei < evs.len() && evs[ei].0 <= at {
            c.note_on(evs[ei].1, evs[ei].2);
            ei += 1;
        }
        c.process(&mut ol[at..end], &mut or[at..end]);
        at = end;
    }
    (ol, or, c)
}

fn rms_db(l: &[f32], r: &[f32], sr: f64, a: f64, b: f64) -> f64 {
    let i0 = ((a * sr) as usize).min(l.len());
    let i1 = ((b * sr) as usize).min(l.len());
    let s: f64 = l[i0..i1].iter().chain(&r[i0..i1]).map(|&x| (x as f64).powi(2)).sum();
    let rms = (s / (2.0 * (i1 - i0).max(1) as f64)).sqrt();
    if rms > 1e-12 { 20.0 * rms.log10() } else { -120.0 }
}

fn stereo_corr(l: &[f32], r: &[f32]) -> f64 {
    let (mut ll, mut rr, mut lr) = (0.0f64, 0.0f64, 0.0f64);
    for (&a, &b) in l.iter().zip(r) {
        let (a, b) = (a as f64, b as f64);
        ll += a * a;
        rr += b * b;
        lr += a * b;
    }
    if ll > 0.0 && rr > 0.0 { lr / (ll * rr).sqrt() } else { 0.0 }
}

/// The default Ride opens with a crisp stick transient (0-3 ms much louder than the wash),
/// and Impact strongly controls that transient without changing the 100-500 ms wash.
#[test]
fn ride_has_crisp_stick_attack_and_responsive_impact() {
    let sr = 48_000.0;
    let (dl0, dr0, _) = render_ride(&[("impact", 0.0)], &[(0.0, 60, 100)], sr, 1.0);
    let (dld, drd, _) = render_ride(&[], &[(0.0, 60, 100)], sr, 1.0);
    let (dl1, dr1, _) = render_ride(&[("impact", 1.0)], &[(0.0, 60, 100)], sr, 1.0);

    let atk0 = rms_db(&dl0, &dr0, sr, 0.0, 0.003);
    let atkd = rms_db(&dld, &drd, sr, 0.0, 0.003);
    let atk1 = rms_db(&dl1, &dr1, sr, 0.0, 0.003);
    let wash_d = rms_db(&dld, &drd, sr, 0.1, 0.4);
    let wash_0 = rms_db(&dl0, &dr0, sr, 0.1, 0.4);
    let wash_1 = rms_db(&dl1, &dr1, sr, 0.1, 0.4);

    assert!(atkd > wash_d + 12.0, "default stick attack ({atkd:.1} dB) must stand well above wash ({wash_d:.1} dB)");
    assert!(atk1 - atk0 > 12.0, "Impact 0->1 must boost 0-3ms attack strongly ({atk0:.1} -> {atk1:.1} dB)");
    assert!((wash_1 - wash_0).abs() < 1.0, "Impact must leave the sustained wash intact ({wash_0:.1} vs {wash_1:.1} dB)");
}

/// Tail controls the diffuse sustain wash after ~20 ms while leaving the initial 0-10 ms strike untouched.
#[test]
fn ride_tail_controls_diffuse_sustain_not_attack() {
    let sr = 48_000.0;
    let (l0, r0, _) = render_ride(&[("tail", 0.0)], &[(0.0, 60, 100)], sr, 1.5);
    let (l1, r1, _) = render_ride(&[("tail", 1.0)], &[(0.0, 60, 100)], sr, 1.5);

    let atk0 = rms_db(&l0, &r0, sr, 0.0, 0.008);
    let atk1 = rms_db(&l1, &r1, sr, 0.0, 0.008);
    let sus0 = rms_db(&l0, &r0, sr, 0.2, 1.0);
    let sus1 = rms_db(&l1, &r1, sr, 0.2, 1.0);

    assert!((atk1 - atk0).abs() < 0.5, "Tail must not smear or attenuate the 0-8ms attack ({atk0:.1} vs {atk1:.1} dB)");
    assert!(sus1 - sus0 > 4.0 && sus1 - sus0 < 10.0, "Tail 0->1 should add ~6 dB of diffuse sustain ({sus0:.1} -> {sus1:.1} dB)");
}

/// Repeated 8th-note strikes excite the ringing plate additively without cutting out or dipping.
#[test]
fn ride_groove_does_not_drop_out_on_retrigger() {
    let sr = 48_000.0;
    let (l, r, _) = render_ride(&[], &[(0.0, 60, 100), (0.25, 60, 100), (0.50, 60, 100), (0.75, 60, 100)], sr, 1.5);
    let before_hit2 = rms_db(&l, &r, sr, 0.23, 0.25);
    let at_hit2 = rms_db(&l, &r, sr, 0.25, 0.255);
    let wash_after1 = rms_db(&l, &r, sr, 0.10, 0.24);
    let wash_after4 = rms_db(&l, &r, sr, 0.85, 0.99);

    assert!(at_hit2 > before_hit2 + 10.0, "hit 2 must land with a crisp ping ({at_hit2:.1} vs pre-hit {before_hit2:.1} dB)");
    assert!(wash_after4 > wash_after1 + 1.0, "repeated hits should build wash naturally ({wash_after1:.1} -> {wash_after4:.1} dB)");
    assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() < 1.5), "groove stays finite and controlled");
}

/// Character adds a wide stereo splash in 3-20 ms; Width widens the stereo image;
/// Edge shortens and dries at 0 vs lush at 1; Bell boosts the sustained bell ring;
/// Tune/note clamp cleanly below note 48 (monotonic, no bass boom).
#[test]
fn ride_knobs_shape_sound_as_expected() {
    let sr = 48_000.0;
    // Character: 3-20ms splash + stereo widening.
    let (cl0, cr0, _) = render_ride(&[("character", 0.0)], &[(0.0, 60, 100)], sr, 1.0);
    let (cl1, cr1, _) = render_ride(&[("character", 1.0)], &[(0.0, 60, 100)], sr, 1.0);
    assert!(
        rms_db(&cl1, &cr1, sr, 0.003, 0.02) > rms_db(&cl0, &cr0, sr, 0.003, 0.02) + 5.0,
        "Character=1 should strongly boost the 3-20ms splash"
    );
    assert!(stereo_corr(&cl1, &cr1) < stereo_corr(&cl0, &cr0) - 0.25, "Character=1 should widen stereo correlation");

    // Width: 0 narrower than 1.
    let (wl0, wr0, _) = render_ride(&[("width", 0.0)], &[(0.0, 60, 100)], sr, 1.0);
    let (wl1, wr1, _) = render_ride(&[("width", 1.0)], &[(0.0, 60, 100)], sr, 1.0);
    assert!(stereo_corr(&wl0, &wr0) > stereo_corr(&wl1, &wr1) + 0.3, "Width=1 should be wider than Width=0");

    // Edge: 0 shorter/drier than 1.
    let (el0, er0, _) = render_ride(&[("edge", 0.0)], &[(0.0, 60, 100)], sr, 1.5);
    let (el1, er1, _) = render_ride(&[("edge", 1.0)], &[(0.0, 60, 100)], sr, 1.5);
    assert!(
        rms_db(&el1, &er1, sr, 0.4, 1.2) > rms_db(&el0, &er0, sr, 0.4, 1.2) + 15.0,
        "Edge=1 should ring much longer/fuller than Edge=0"
    );

    // Bell: boosts mid/late sustain.
    let (bl0, br0, _) = render_ride(&[("bell", 0.0)], &[(0.0, 60, 100)], sr, 1.2);
    let (bl1, br1, _) = render_ride(&[("bell", 1.0)], &[(0.0, 60, 100)], sr, 1.2);
    assert!(rms_db(&bl1, &br1, sr, 0.1, 0.8) > rms_db(&bl0, &br0, sr, 0.1, 0.8) + 4.0, "Bell=1 should boost the bell ring");

    // Low notes clamp at Tune=0 instead of bending back up.
    let (n36l, n36r, _) = render_ride(&[], &[(0.0, 36, 100)], sr, 0.5);
    let (n48l, n48r, _) = render_ride(&[], &[(0.0, 48, 100)], sr, 0.5);
    assert!(
        (rms_db(&n36l, &n36r, sr, 0.05, 0.4) - rms_db(&n48l, &n48r, sr, 0.05, 0.4)).abs() < 0.5,
        "note 36 should match clamped note 48"
    );
}

/// Rapid 32nd-note rolls, multiple sample rates (44.1k, 48k, 96k), choke, and eventual silence all stay clean.
#[test]
fn ride_handles_rolls_sample_rates_choke_and_silence() {
    for sr in [44_100.0, 48_000.0, 96_000.0] {
        let notes: Vec<(f64, i64, i64)> = (0..16).map(|i| (i as f64 * 0.0625, 60, 120)).collect();
        let (l, r, mut c) = render_ride(&[("decay", 0.3), ("bell", 0.5)], &notes, sr, 1.2);
        let peak = l.iter().chain(&r).fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(peak > 0.1 && peak < 2.0 && l.iter().chain(&r).all(|x| x.is_finite()), "sr={sr} roll peak={peak}");
        assert_eq!(c.voices(), 1);
        c.stop();
        let (mut bl, mut br) = (vec![0.0f32; 512], vec![0.0f32; 512]);
        for _ in 0..((sr * 0.25) as usize / 512 + 2) {
            c.process(&mut bl, &mut br);
        }
        assert_eq!(c.voices(), 0, "sr={sr}: choke should silence the ride");
    }

    // Natural decay to silence (Decay=0 ends within ~2 s).
    let (_, _, c) = render_ride(&[("decay", 0.0)], &[(0.0, 60, 100)], 48_000.0, 3.0);
    assert_eq!(c.voices(), 0, "short decay should report silent once faded out");
}
