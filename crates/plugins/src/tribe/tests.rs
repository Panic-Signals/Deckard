use super::*;
use crate::native::{self, CLASSES, Instance};
use std::f64::consts::TAU;

const SR: f64 = 48_000.0;

/// A fresh Tribe with `set` applied.
fn tribe(set: &[(u32, f64)]) -> Instance {
    let mut inst = Instance::new(&CLASS, SR);
    for &(id, v) in set {
        inst.set_param(id, v);
    }
    inst
}

/// `frames` of output in blocks of `block`, with `partner(i)` (i counted from this call's first frame) on the
/// side-chain when given.
fn render_full(
    inst: &mut Instance,
    frames: usize,
    block: usize,
    partner: Option<&dyn Fn(usize) -> f32>,
    t: &Transport,
) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (Vec::new(), Vec::new());
    let mut done = 0;
    while done < frames {
        let k = (frames - done).min(block);
        let sc: Option<Vec<f32>> = partner.map(|f| (done..done + k).map(f).collect());
        let (a, b) = inst.process_input_sc(k, t, None, sc.as_deref().map(|s| (s, s)));
        l.extend_from_slice(a);
        r.extend_from_slice(b);
        done += k;
    }
    (l, r)
}

fn render_with(inst: &mut Instance, frames: usize, block: usize, partner: Option<&dyn Fn(usize) -> f32>) -> (Vec<f32>, Vec<f32>) {
    render_full(inst, frames, block, partner, &Transport::default())
}

fn render(inst: &mut Instance, frames: usize) -> (Vec<f32>, Vec<f32>) {
    render_with(inst, frames, crate::MAX_BLOCK, None)
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

fn sine300(i: usize) -> f32 {
    (0.8 * (TAU * 300.0 * i as f64 / SR).sin()) as f32
}

/// Full-scale white noise, the same for the same `i`.
fn noise(i: usize) -> f32 {
    let mut s = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    s ^= s << 13;
    s ^= s >> 7;
    s ^= s << 17;
    (s >> 11) as f32 / (1u64 << 52) as f32 - 1.0
}

fn max_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).fold(0.0f32, |m, (x, y)| m.max((x - y).abs()))
}

fn finite_under(x: &[f32], bound: f32) -> bool {
    x.iter().all(|v| v.is_finite() && v.abs() < bound)
}

fn default_of(id: u32) -> f64 {
    PARAMS.iter().find(|p| p.id == id).unwrap().default
}

#[test]
fn a_fresh_tribe_is_a_drum() {
    let mut inst = tribe(&[]);
    assert_eq!(peak(&render(&mut inst, 4800).0), 0.0, "silent before a hit");
    inst.note_on(60, 100);
    let (l, r) = render(&mut inst, 3 * 48_000);
    assert!(peak(&l[..2400]) > 0.05 && peak(&r[..2400]) > 0.05, "sounds at once: {}", peak(&l[..2400]));
    assert!(peak(&l[96_000..]) < 1e-4 && peak(&r[96_000..]) < 1e-4, "dies away: {}", peak(&l[96_000..]));
    assert!(finite_under(&l, 4.0) && finite_under(&r, 4.0));
}

#[test]
fn the_class_is_registered() {
    let c = native::find(b"DECKARD:Tribe001").expect("Tribe is listed");
    assert!(std::ptr::eq(c, &CLASS));
    assert_eq!(c.name, "Tribe");
    assert!(c.instrument && !c.scope);
    assert_eq!(CLASSES[0].name, "Replicant");
    let ids: Vec<u32> = PARAMS.iter().map(|p| p.id).collect();
    assert_eq!(ids, [1, 2, 3, 4, 5, 6, 7, 8, 20, 21, 30, 31, 32, 40, 41, 42, 50, 51]);
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), ids.len(), "ids unique");
    for page in PAGES {
        for (id, _) in page.knobs {
            assert!(ids.contains(id), "{} knob {id} is a parameter", page.name);
        }
    }
    assert_eq!(PAGES.iter().map(|p| p.name).collect::<Vec<_>>(), ["Voice", "Tone", "Delay", "Side-Chain Effects"]);
    assert!(Instance::new(&CLASS, SR).has_sidechain(), "takes a partner");
}

#[test]
fn pitch_knob_reads_in_hz_and_plays_it() {
    let knob = |hz: f64| ((hz.sqrt() - 5.59) / 88.05).sqrt();
    let v440 = knob(440.0);
    let mut inst = tribe(&[(MOD_DEPTH, 0.5), (PITCH, v440), (DECAY, 1.0)]);
    inst.note_on(60, 100);
    let (l, _) = render(&mut inst, 48_000);
    let x = &l[4800..];
    let ups = x.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    let hz = ups as f64 * SR / x.len() as f64;
    assert!((hz - 440.0).abs() < 2.0, "{hz} Hz");
    assert_eq!(inst.param_text(PITCH, default_of(PITCH)), "100 Hz");
    assert_eq!(inst.param_text(PITCH, 1.0), "8.77 kHz");
    assert_eq!(inst.param_text(PITCH, knob(1200.0)), "1.20 kHz");
    assert_eq!(inst.param_text(PITCH, 0.0), "31 Hz");
}

#[test]
fn texts() {
    let mut inst = tribe(&[]);
    let t = |inst: &Instance, id, v| inst.param_text(id, v);
    assert_eq!(t(&inst, WAVE, 0.0), "Sine");
    assert_eq!(t(&inst, WAVE, 1.0 / 3.0), "Triangle");
    assert_eq!(t(&inst, WAVE, 2.0 / 3.0), "Square");
    assert_eq!(t(&inst, WAVE, 1.0), "Saw");
    assert_eq!(t(&inst, GRAIN_SPEED, 0.0), "0");
    assert_eq!(t(&inst, GRAIN_SPEED, default_of(GRAIN_SPEED)), "64");
    assert_eq!(t(&inst, GRAIN_SPEED, 40.0 / 127.0), "40");
    assert_eq!(t(&inst, GRAIN_SPEED, 1.0), "127");
    assert_eq!(t(&inst, GRAIN_BALANCE, 0.0), "Off");
    assert_eq!(t(&inst, GRAIN_BALANCE, 0.5), "50 %");
    assert_eq!(t(&inst, MOD_TYPE, 1.0), "Envelope");
    assert_eq!(t(&inst, MOD_TYPE, 0.6), "S&H");
    // With the envelope (the default type), Speed reads as the sweep's length.
    assert_eq!(t(&inst, MOD_SPEED, 0.0), "6.35 s");
    assert_eq!(t(&inst, MOD_SPEED, default_of(MOD_SPEED)), "55 ms");
    assert_eq!(t(&inst, MOD_SPEED, 1.0), "7 ms");
    assert_eq!(t(&inst, MOD_DEPTH, 0.65), "+30");
    assert_eq!(t(&inst, MOD_DEPTH, 0.5), "0");
    assert_eq!(t(&inst, MOD_DEPTH, 0.0), "-100");
    assert_eq!(t(&inst, DECAY, 0.0), "10 ms");
    assert_eq!(t(&inst, DECAY, (150f64).ln() / 860f64.ln()), "1.50 s");
    assert_eq!(t(&inst, DECAY, 1.0), "8.60 s");
    assert_eq!(t(&inst, LEVEL, 0.8), "80 %");
    assert_eq!(t(&inst, PAN, 0.5), "C");
    assert_eq!(t(&inst, PAN, 0.25), "50L");
    assert_eq!(t(&inst, PAN, 0.75), "50R");
    assert_eq!(t(&inst, DECIM_FREQ, 0.0), "Off");
    assert_eq!(t(&inst, DECIM_FREQ, 4f64.ln() / 96f64.ln()), "12.0 kHz");
    assert_eq!(t(&inst, DECIM_BITS, 0.0), "Off");
    assert_eq!(t(&inst, DECIM_BITS, 1e-6), "16.0 bit");
    assert_eq!(t(&inst, DECIM_BITS, 6.0 / 14.0), "10.0 bit");
    assert_eq!(t(&inst, DECIM_BITS, 1.0), "2.0 bit");
    assert_eq!(t(&inst, DELAY_TIME, default_of(DELAY_TIME)), "250 ms");
    assert_eq!(t(&inst, DELAY_TIME, (240f64).ln() / 400f64.ln()), "1.20 s");
    assert_eq!(t(&inst, DELAY_SYNC, 0.0), "Off");
    assert_eq!(t(&inst, DELAY_SYNC, 1.0), "On");
    inst.set_param(DELAY_SYNC, 1.0);
    assert_eq!(t(&inst, DELAY_TIME, 5.0 / 15.0), "1");
    assert_eq!(t(&inst, DELAY_TIME, 0.0), "1/4");
    assert_eq!(t(&inst, DELAY_TIME, 6.0 / 15.0), "1.33");
    assert_eq!(t(&inst, DELAY_TIME, 1.0), "8");
}

/// Every hit plays at the same level, whatever its velocity.
#[test]
fn velocity_does_not_change_the_level() {
    let hit_peak = |velocity| {
        let mut inst = tribe(&[(MOD_DEPTH, 0.5)]);
        inst.note_on(60, velocity);
        peak(&render(&mut inst, 4800).0)
    };
    assert!(hit_peak(100) > 0.1);
    assert_eq!(hit_peak(1), hit_peak(100));
    assert_eq!(hit_peak(127), hit_peak(100));
}

/// A project saved when Tribe had an Accent knob (id 9) still loads, and its other settings hold.
#[test]
fn a_saved_accent_is_ignored() {
    // The state's header: its magic, version 1, and three values.
    let mut old = b"DKRD".to_vec();
    old.extend_from_slice(&1u32.to_le_bytes());
    old.extend_from_slice(&3u32.to_le_bytes());
    for (id, v) in [(PITCH, 0.4f64), (9, 1.0), (DECAY, 0.25)] {
        old.extend_from_slice(&id.to_le_bytes());
        old.extend_from_slice(&v.to_le_bytes());
    }
    // No extra engine data follows.
    old.extend_from_slice(&0u32.to_le_bytes());
    let mut inst = tribe(&[]);
    inst.load(&old).unwrap();
    assert_eq!((inst.param_value(PITCH), inst.param_value(DECAY), inst.param_value(9)), (0.4, 0.25, 0.0));
}

#[test]
fn no_partner_ring_and_cross_do_nothing() {
    let play = |set: &[(u32, f64)]| {
        let mut inst = tribe(set);
        inst.note_on(60, 100);
        render_with(&mut inst, 9600, 256, None)
    };
    assert_eq!(play(&[(RING, 1.0), (CROSS, 1.0)]), play(&[(RING, 0.0), (CROSS, 0.0)]));
}

#[test]
fn ring_needs_both_to_sound() {
    let play = |ring: f64, partner: &dyn Fn(usize) -> f32| {
        let mut inst = tribe(&[(RING, ring)]);
        inst.note_on(60, 100);
        render_with(&mut inst, 9600, crate::MAX_BLOCK, Some(partner)).0
    };
    let silent = play(1.0, &|_| 0.0);
    assert!(peak(&silent) < 1e-6, "a silent partner silences it: {}", peak(&silent));
    let rung = play(1.0, &sine300);
    assert!(peak(&rung) > 0.01, "sounds with a partner: {}", peak(&rung));
    assert!(max_diff(&rung, &play(0.0, &sine300)) > 0.01, "and differs from no ring");
}

#[test]
fn cross_mod_changes_the_spectrum() {
    let play = |cross: f64| {
        let mut inst = tribe(&[(CROSS, cross)]);
        inst.note_on(60, 100);
        render_with(&mut inst, 9600, crate::MAX_BLOCK, Some(&sine300)).0
    };
    let crossed = play(0.5);
    assert!(finite_under(&crossed, 4.0));
    assert!(max_diff(&crossed, &play(0.0)) > 0.01);
}

#[test]
fn decimator_and_low_boost_reach_the_output() {
    let play = |set: &[(u32, f64)]| {
        let mut inst = tribe(set);
        inst.note_on(60, 100);
        render(&mut inst, 9600).0
    };
    let plain = play(&[]);
    for id in [LOW_BOOST, DECIM_FREQ, DECIM_BITS] {
        assert!(max_diff(&play(&[(id, 1.0)]), &plain) > 0.01, "{id} at 1 changes the sound");
        assert_eq!(play(&[(id, 1.0), (id, 0.0)]), plain, "{id} back at 0 is the default sound");
    }
}

/// Where the first echo of a short hit peaks, in ms.
fn echo_ms(set: &[(u32, f64)], tempo: f64) -> f64 {
    let mut inst = tribe(&[(DELAY_DEPTH, 0.6), (DECAY, 0.0), (MOD_DEPTH, 0.5)]);
    for &(id, v) in set {
        inst.set_param(id, v);
    }
    inst.note_on(60, 100);
    let t = Transport { tempo, ..Transport::default() };
    let (l, _) = render_full(&mut inst, 19_200, crate::MAX_BLOCK, None, &t);
    // The dry hit has gone by 50 ms; look from there to 400 ms.
    let i = (2400..l.len()).max_by(|&a, &b| l[a].abs().total_cmp(&l[b].abs())).unwrap();
    i as f64 * 1000.0 / SR
}

#[test]
fn delay_repeats_and_follows_tempo() {
    let free = echo_ms(&[], 120.0);
    assert!((free - 250.0).abs() < 5.0, "free: {free} ms");
    let synced = echo_ms(&[(DELAY_SYNC, 1.0), (DELAY_TIME, 5.0 / 15.0)], 120.0);
    assert!((synced - 125.0).abs() < 5.0, "a 16th at 120: {synced} ms");
    let slow = echo_ms(&[(DELAY_SYNC, 1.0), (DELAY_TIME, 5.0 / 15.0)], 60.0);
    assert!((slow - 250.0).abs() < 5.0, "a 16th at 60: {slow} ms");
}

#[test]
fn delay_tail_outlives_the_voice_and_reset_clears_it() {
    let v50 = 5f64.ln() / 400f64.ln();
    let mut inst = tribe(&[(DELAY_DEPTH, 0.8), (DECAY, v50)]);
    inst.note_on(60, 100);
    let (l, _) = render(&mut inst, 57_600);
    let tail = rms(&l[45_600..50_400]);
    assert!(tail > 1e-3, "echoes at 1 s: {tail}");
    inst.all_notes_off();
    let (l, r) = render(&mut inst, 4800);
    assert_eq!((peak(&l), peak(&r)), (0.0, 0.0), "reset silences the tail");
}

#[test]
fn pan_moves_the_voice() {
    let play = |pan: f64| {
        let mut inst = tribe(&[(PAN, pan)]);
        inst.note_on(60, 100);
        let (l, r) = render(&mut inst, 4800);
        (peak(&l), peak(&r))
    };
    let (l, r) = play(0.0);
    assert!(l > 0.05 && r < 1e-3 * l, "hard left: {l} {r}");
    let (l, r) = play(1.0);
    assert!(r > 0.05 && l < 1e-3 * r, "hard right: {l} {r}");
    let (l, r) = play(0.5);
    assert!(l > 0.05 && (l - r).abs() < 1e-6, "centre: {l} {r}");
}

#[test]
fn block_size_does_not_change_the_sound() {
    let play = |block: usize| {
        let mut inst = tribe(&[(DECIM_FREQ, 0.3), (DECIM_BITS, 0.3), (DELAY_DEPTH, 0.5), (DELAY_TIME, 0.2), (RING, 0.5), (CROSS, 0.3)]);
        inst.note_on(60, 110);
        let (mut l, mut r) = render_with(&mut inst, 4800, block, Some(&sine300));
        // Knobs that glide, moved mid-sound.
        for (id, v) in [(LEVEL, 0.3), (PAN, 0.2), (RING, 0.9), (CROSS, 0.0)] {
            inst.set_param(id, v);
        }
        inst.note_on(48, 90);
        let (l2, r2) = render_with(&mut inst, 9600, block, Some(&sine300));
        l.extend(l2);
        r.extend(r2);
        (l, r)
    };
    let (l, r) = play(crate::MAX_BLOCK);
    for block in [1, 7, 64] {
        let (l2, r2) = play(block);
        assert!(max_diff(&l, &l2) < 1e-6 && max_diff(&r, &r2) < 1e-6, "block {block}");
    }
}

#[test]
fn every_extreme_is_stable() {
    for p in PARAMS {
        for v in [0.0, 1.0] {
            let mut inst = tribe(&[(p.id, v)]);
            inst.note_on(60, 127);
            let (l, r) = render_with(&mut inst, 96_000, crate::MAX_BLOCK, Some(&noise));
            assert!(finite_under(&l, 8.0) && finite_under(&r, 8.0), "{} = {v}", p.name);
        }
    }
    let all: Vec<(u32, f64)> = PARAMS.iter().map(|p| (p.id, 1.0)).collect();
    let mut inst = tribe(&all);
    inst.note_on(127, 127);
    let (l, r) = render_with(&mut inst, 96_000, crate::MAX_BLOCK, Some(&noise));
    assert!(finite_under(&l, 8.0) && finite_under(&r, 8.0), "everything at 1");
}

#[test]
fn bad_values_never_reach_the_sound() {
    let mut e = Tribe::new(SR);
    for p in PARAMS {
        for bad in [f64::NAN, 5.0, -5.0] {
            let _ = e.text(p.id, bad); // reads without panicking
        }
    }
    for p in PARAMS {
        e.set_param(p.id, 1.0);
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 5.0, -5.0] {
            e.set_param(p.id, bad);
        }
    }
    e.note_on(60, 127);
    let t = Transport::default();
    let sc: Vec<f32> = (0..crate::MAX_BLOCK).map(noise).collect();
    for _ in 0..48 {
        let (mut l, mut r) = (vec![0.0; crate::MAX_BLOCK], vec![0.0; crate::MAX_BLOCK]);
        e.process_sc(&mut l, &mut r, Some((&sc, &sc)), &t);
        assert!(finite_under(&l, 8.0) && finite_under(&r, 8.0));
    }
}

#[test]
fn state_round_trips() {
    let set = [(PITCH, 0.4), (MOD_TYPE, 0.4), (DELAY_SYNC, 1.0), (DELAY_TIME, 5.0 / 15.0), (RING, 0.3), (DELAY_DEPTH, 0.5)];
    let mut a = tribe(&set);
    let saved = a.save();
    let mut b = Instance::new(&CLASS, SR);
    b.load(&saved).unwrap();
    assert_eq!(b.param_value(PITCH), 0.4);
    assert_eq!(b.param_text(MOD_TYPE, b.param_value(MOD_TYPE)), "Triangle");
    assert_eq!(b.param_text(DELAY_TIME, b.param_value(DELAY_TIME)), "1");
    assert_eq!(b.save(), saved);
    a.note_on(60, 100);
    b.note_on(60, 100);
    let t = Transport { tempo: 120.0, ..Transport::default() };
    let ra = render_full(&mut a, 24_000, crate::MAX_BLOCK, Some(&sine300), &t);
    let rb = render_full(&mut b, 24_000, crate::MAX_BLOCK, Some(&sine300), &t);
    assert_eq!(ra, rb, "the loaded one sounds the same");
}

#[test]
fn rapid_hits_do_not_click_or_pile_up() {
    let mut one = tribe(&[]);
    one.note_on(60, 100);
    let single = peak(&render(&mut one, 24_000).0);
    let mut inst = tribe(&[]);
    let mut out = Vec::new();
    for _ in 0..32 {
        inst.note_on(60, 100);
        out.extend(render(&mut inst, 480).0);
    }
    out.extend(render(&mut inst, 24_000).0);
    assert!(peak(&out) <= 1.5 * single, "{} vs {single}", peak(&out));
}

#[test]
fn glides_settle_to_exactly_zero() {
    let mut t = Tribe::new(SR);
    let (mut l, mut r) = (vec![0.0; crate::MAX_BLOCK], vec![0.0; crate::MAX_BLOCK]);
    let mut run = |t: &mut Tribe, seconds: f64| {
        for _ in 0..(seconds * SR) as usize / crate::MAX_BLOCK {
            t.process_sc(&mut l, &mut r, None, &Transport::default());
        }
    };
    for (id, v) in [(RING, 1.0), (CROSS, 1.0), (LEVEL, 1.0), (PAN, 0.5)] {
        t.set_param(id, v);
    }
    run(&mut t, 0.1);
    for (id, v) in [(RING, 0.0), (CROSS, 0.0), (PAN, 0.0)] {
        t.set_param(id, v);
    }
    run(&mut t, 2.0);
    assert_eq!((t.ring.now, t.cross.now, t.gains[1].now), (0.0, 0.0, 0.0));
    t.set_param(LEVEL, 0.0);
    run(&mut t, 2.0);
    assert_eq!((t.gains[0].now, t.gains[1].now), (0.0, 0.0));
}

/// With Grain up, a short drum's first slice (62.5 ms at the default Speed) keeps repeating after the
/// drum itself has gone, until the next slice is recorded at 312.5 ms.
#[test]
fn grain_holds_a_decayed_drum() {
    let late = |balance: f64| {
        let mut inst = tribe(&[(DECAY, 0.0), (GRAIN_BALANCE, balance)]);
        inst.note_on(60, 127);
        let (l, _) = render(&mut inst, 48_000);
        peak(&l[9600..14_400])
    };
    assert!(late(0.0) < 1e-4, "the plain drum should be gone");
    assert!(late(1.0) > 0.05, "the grain should still sound");
}

/// Low Boost's filter rings out to exactly zero, without passing through subnormal values.
#[test]
fn low_boost_tail_has_no_subnormals() {
    let mut inst = tribe(&[(LOW_BOOST, 0.5), (DECAY, 0.0)]);
    inst.note_on(60, 127);
    let (l, _) = render(&mut inst, 2 * 48_000);
    assert!(l.iter().all(|v| *v == 0.0 || v.abs() >= f32::MIN_POSITIVE), "subnormals in the tail");
    assert!(l[48_000..].iter().all(|v| *v == 0.0), "the tail never ends");
}

/// Mod Depth and Pan go both ways from the middle, so their knobs fill from the centre.
#[test]
fn the_two_sided_knobs_say_so() {
    let centred: Vec<u32> = CLASS.params.iter().filter(|p| p.centred).map(|p| p.id).collect();
    assert_eq!(centred, [MOD_DEPTH, PAN]);
}

/// With any other type, Speed reads as the modulator's rate.
#[test]
fn speed_reads_in_hz_for_a_repeating_type() {
    let mut inst = Instance::new(&CLASS, SR);
    inst.set_param(MOD_TYPE, 0.0);
    let t = |v: f64| inst.param_text(MOD_SPEED, v);
    assert_eq!(t(0.0), "0.03 Hz");
    assert_eq!(t(65.0 / 127.0), "27 Hz");
    assert_eq!(t(1.0), "5.00 kHz");
}
