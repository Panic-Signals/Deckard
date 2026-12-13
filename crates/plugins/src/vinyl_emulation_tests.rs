use super::native::{self, Engine, Instance};
use super::vinyl_emulation::{EventEnvelope, OnePole, ParameterRamp, Random, drive_curve, pitch_speed};
use crate::Transport;

const SAMPLE_RATE: f64 = 48_000.0;
const PARAM_NAMES: [&str; 10] = ["HISS", "CRACKLE", "DUST", "DENSITY", "RUMBLE", "AGE", "DRIVE", "MIX", "GAIN", "PITCH"];

fn vinyl_class() -> &'static native::Class {
    native::CLASSES.iter().copied().find(|class| class.name == "Vinyl Emulation").expect("Vinyl Emulation is registered")
}

fn render(engine: &mut dyn Engine, input: &[f32]) -> Vec<f32> {
    let mut left = input.to_vec();
    let mut right = input.to_vec();
    engine.process(&mut left, &mut right, &Transport::default());
    left
}

#[test]
fn metadata_declares_vinyl_emulation_as_a_registered_effect() {
    let class = vinyl_class();

    assert!(!class.instrument);
    assert_eq!(class.params.len(), PARAM_NAMES.len());
    assert_eq!(class.params.iter().map(|param| param.short).collect::<Vec<_>>(), PARAM_NAMES,);

    let mut ids = class.params.iter().map(|param| param.id).collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), class.params.len());

    for page in class.pages {
        assert!(page.knobs.len() <= 8);
        for (id, _) in page.knobs {
            assert!(class.params.iter().any(|param| param.id == *id));
        }
    }
}

#[test]
fn metadata_keeps_two_switchable_pages_with_gain_and_pitch() {
    let class = vinyl_class();
    assert_eq!(class.pages.len(), 2);
    assert_eq!(class.pages[0].name, "Surface");
    assert_eq!(class.pages[0].knobs.len(), 8);
    assert_eq!(class.pages[0].knobs, &[(1, ""), (2, ""), (3, ""), (4, ""), (10, ""), (5, ""), (6, ""), (9, "")]);
    assert_eq!(class.pages[1].name, "Character");
    assert_eq!(class.pages[1].knobs, &[(7, ""), (8, "")]);
    let pitch = class.params.iter().find(|param| param.short == "PITCH").unwrap();
    assert_eq!(pitch.id, 10);
    assert_eq!(pitch.default, 0.5);
    assert_eq!(pitch.steps, 0);
    assert!(pitch.centred);
}

#[test]
fn metadata_uses_the_requested_default_settings() {
    let class = vinyl_class();
    let defaults: Vec<(&str, f64)> = vec![
        ("HISS", 0.10),
        ("CRACKLE", 0.10),
        ("DUST", 0.50),
        ("DENSITY", 0.20),
        ("PITCH", 0.50),
        ("RUMBLE", 0.10),
        ("AGE", 0.20),
        ("GAIN", 0.50),
        ("DRIVE", 0.10),
        ("MIX", 0.50),
    ];
    for (short, expected) in defaults {
        let param = class.params.iter().find(|param| param.short == short).unwrap();
        assert_eq!(param.default, expected, "default for {short}");
    }
}

#[test]
fn pitch_slider_maps_continuously_to_turntable_speed() {
    assert!((pitch_speed(0.0) - 0.5).abs() < 1.0e-6);
    assert!((pitch_speed(0.5) - 1.0).abs() < 1.0e-6);
    assert!((pitch_speed(1.0) - 2.0).abs() < 1.0e-6);
    assert!(pitch_speed(0.75) > 1.0 && pitch_speed(0.75) < 2.0);
}

#[test]
fn pitch_changes_generated_surface_event_decay_and_rate() {
    let class = vinyl_class();
    let pitch = class.params.iter().find(|param| param.short == "PITCH").unwrap().id;
    let density = class.params.iter().find(|param| param.short == "DENSITY").unwrap().id;
    let mix = class.params.iter().find(|param| param.short == "MIX").unwrap().id;
    let crackle = class.params.iter().find(|param| param.short == "CRACKLE").unwrap().id;
    let dust = class.params.iter().find(|param| param.short == "DUST").unwrap().id;
    let hiss = class.params.iter().find(|param| param.short == "HISS").unwrap().id;
    let rumble = class.params.iter().find(|param| param.short == "RUMBLE").unwrap().id;
    let configure = |value| {
        let mut engine = (class.make)(SAMPLE_RATE);
        engine.set_param(pitch, value);
        engine.set_param(density, 1.0);
        engine.set_param(mix, 1.0);
        engine.set_param(crackle, 1.0);
        engine.set_param(dust, 1.0);
        engine.set_param(hiss, 0.0);
        engine.set_param(rumble, 0.0);
        engine
    };
    let input = vec![0.0; 8192];
    let slow = render(configure(0.0).as_mut(), &input);
    let fast = render(configure(1.0).as_mut(), &input);
    assert_ne!(slow, fast);
}

#[test]
fn pitch_does_not_change_input_when_generated_layers_are_disabled() {
    let class = vinyl_class();
    let pitch = class.params.iter().find(|param| param.short == "PITCH").unwrap().id;
    let mix = class.params.iter().find(|param| param.short == "MIX").unwrap().id;
    let hiss = class.params.iter().find(|param| param.short == "HISS").unwrap().id;
    let crackle = class.params.iter().find(|param| param.short == "CRACKLE").unwrap().id;
    let dust = class.params.iter().find(|param| param.short == "DUST").unwrap().id;
    let rumble = class.params.iter().find(|param| param.short == "RUMBLE").unwrap().id;
    let input = (0..1024).map(|i| (i as f32 * 0.031).sin() * 0.3).collect::<Vec<_>>();
    let configure = |value| {
        let mut engine = (class.make)(SAMPLE_RATE);
        engine.set_param(pitch, value);
        engine.set_param(mix, 0.0);
        engine.set_param(hiss, 0.0);
        engine.set_param(crackle, 0.0);
        engine.set_param(dust, 0.0);
        engine.set_param(rumble, 0.0);
        engine
    };
    assert_eq!(render(configure(0.0).as_mut(), &input), render(configure(1.0).as_mut(), &input));
}

#[test]
fn zero_mix_preserves_the_stereo_dry_signal() {
    let class = vinyl_class();
    let mut engine = (class.make)(SAMPLE_RATE);
    let mix = class.params.iter().find(|param| param.short == "MIX").unwrap().id;
    engine.set_param(mix, 0.0);

    let input = (0..257).map(|i| (i as f32 * 0.037).sin() * 0.4).collect::<Vec<_>>();
    let _ = render(engine.as_mut(), &vec![0.0; 1024]);
    let output = render(engine.as_mut(), &input);

    assert_eq!(output, input);
}

#[test]
fn maximum_settings_produce_only_finite_bounded_audio() {
    let class = vinyl_class();
    let mut engine = (class.make)(SAMPLE_RATE);
    for param in class.params {
        engine.set_param(param.id, 1.0);
    }

    let output = render(engine.as_mut(), &vec![0.0; 4097]);
    assert!(output.iter().all(|sample| sample.is_finite()));
    assert!(output.iter().all(|sample| sample.abs() <= 4.0));
}

#[test]
fn reset_restarts_the_deterministic_noise_sequence() {
    let class = vinyl_class();
    let mut first = (class.make)(SAMPLE_RATE);
    let mut second = (class.make)(SAMPLE_RATE);
    for param in class.params {
        first.set_param(param.id, 0.7);
        second.set_param(param.id, 0.7);
    }

    let input = vec![0.0; 1024];
    first.reset();
    second.reset();
    assert_eq!(render(first.as_mut(), &input), render(second.as_mut(), &input));
}

#[test]
fn reset_restores_parameter_ramps_to_the_configured_values() {
    let class = vinyl_class();
    let mix = class.params.iter().find(|param| param.short == "MIX").unwrap().id;
    let mut interrupted = (class.make)(SAMPLE_RATE);
    let mut fresh = (class.make)(SAMPLE_RATE);
    interrupted.set_param(mix, 1.0);
    fresh.set_param(mix, 1.0);
    let _ = render(interrupted.as_mut(), &vec![0.0; 128]);
    interrupted.reset();
    fresh.reset();
    assert_eq!(render(interrupted.as_mut(), &vec![0.0; 512]), render(fresh.as_mut(), &vec![0.0; 512]));
}

#[test]
fn zero_mix_is_a_true_dry_bypass_with_output_trim_changed() {
    let class = vinyl_class();
    let mut engine = (class.make)(SAMPLE_RATE);
    let mix = class.params.iter().find(|param| param.short == "MIX").unwrap().id;
    let gain = class.params.iter().find(|param| param.short == "GAIN").unwrap().id;
    engine.set_param(mix, 0.0);
    engine.set_param(gain, 1.0);
    let input = vec![0.25, -0.5, 0.75, -1.0];
    let _ = render(engine.as_mut(), &vec![0.0; 1024]);
    assert_eq!(render(engine.as_mut(), &input), input);
}

#[test]
fn all_generated_layers_disabled_keep_silence_silent() {
    let class = vinyl_class();
    let mut engine = (class.make)(SAMPLE_RATE);
    for short in ["HISS", "CRACKLE", "DUST", "RUMBLE"] {
        let id = class.params.iter().find(|param| param.short == short).unwrap().id;
        engine.set_param(id, 0.0);
    }
    let mix = class.params.iter().find(|param| param.short == "MIX").unwrap().id;
    engine.set_param(mix, 1.0);
    let _ = render(engine.as_mut(), &vec![0.0; 1024]);
    let mut left = vec![0.0; 17];
    let mut right = vec![0.0; 31];
    engine.process(&mut left, &mut right, &Transport::default());
    assert!(left.into_iter().chain(right).all(|sample| sample == 0.0));
}

#[test]
fn non_finite_parameters_cannot_poison_audio() {
    let class = vinyl_class();
    let mut engine = (class.make)(SAMPLE_RATE);
    for (value, param) in [(f64::NAN, "HISS"), (f64::INFINITY, "CRACKLE"), (f64::NEG_INFINITY, "DUST")] {
        let id = class.params.iter().find(|candidate| candidate.short == param).unwrap().id;
        engine.set_param(id, value);
    }
    let output = render(engine.as_mut(), &vec![0.0; 1024]);
    assert!(output.iter().all(|sample| sample.is_finite()));
}

#[test]
fn each_noise_control_can_change_silent_input() {
    let class = vinyl_class();
    for short in ["HISS", "CRACKLE", "DUST", "RUMBLE"] {
        let mut engine = (class.make)(SAMPLE_RATE);
        let id = class.params.iter().find(|param| param.short == short).unwrap().id;
        engine.set_param(id, 1.0);
        let output = render(engine.as_mut(), &vec![0.0; 4096]);
        assert!(output.iter().any(|sample| sample.abs() > 1.0e-6), "{short} is silent");
    }
}

#[test]
fn random_is_repeatable_and_bounded() {
    let mut first = Random::new(0x1234_5678);
    let mut second = Random::new(0x1234_5678);
    for _ in 0..128 {
        assert_eq!(first.next_u32(), second.next_u32());
        let value = first.next_bipolar();
        let _ = second.next_bipolar();
        assert!((-1.0..=1.0).contains(&value));
    }
}

#[test]
fn one_pole_is_finite_and_resettable() {
    let mut filter = OnePole::low_pass(48_000.0, 1_000.0);
    let first = filter.process(1.0);
    assert!(first.is_finite());
    filter.process(-0.5);
    filter.reset();
    assert_eq!(filter.process(1.0), first);
}

#[test]
fn parameter_ramp_reaches_a_bounded_target() {
    let mut ramp = ParameterRamp::new(0.0, 1.0, 10);
    for _ in 0..10 {
        let value = ramp.next();
        assert!((0.0..=1.0).contains(&value));
    }
    assert_eq!(ramp.next(), 1.0);
}

#[test]
fn event_envelope_decays_to_zero() {
    let mut envelope = EventEnvelope::new(1.0, 0.5);
    let mut previous = envelope.next();
    assert!(previous > 0.0);
    for _ in 0..32 {
        let current = envelope.next();
        assert!(current <= previous);
        previous = current;
    }
    assert_eq!(envelope.next(), 0.0);
}

#[test]
fn crackle_and_dust_are_audible_at_maximum() {
    let class = vinyl_class();
    let mix = class.params.iter().find(|param| param.short == "MIX").unwrap().id;
    let gain = class.params.iter().find(|param| param.short == "GAIN").unwrap().id;
    let pitch = class.params.iter().find(|param| param.short == "PITCH").unwrap().id;
    let input = vec![0.0; 32_768];
    for (short, threshold) in [("CRACKLE", 0.1), ("DUST", 0.2)] {
        let mut engine = (class.make)(SAMPLE_RATE);
        engine.set_param(mix, 1.0);
        engine.set_param(gain, 0.5);
        engine.set_param(pitch, 0.5);
        engine.set_param(class.params.iter().find(|param| param.short == short).unwrap().id, 1.0);
        let output = render(engine.as_mut(), &input);
        let max_abs = output.iter().map(|x| x.abs()).fold(0.0_f32, f32::max);
        assert!(max_abs > threshold, "{short} at maximum is too quiet: {max_abs}");
    }
}

#[test]
fn density_changes_crackle_activity() {
    let class = vinyl_class();
    let density = class.params.iter().find(|param| param.short == "DENSITY").unwrap().id;
    let crackle = class.params.iter().find(|param| param.short == "CRACKLE").unwrap().id;
    let mix = class.params.iter().find(|param| param.short == "MIX").unwrap().id;
    let mut sparse = (class.make)(SAMPLE_RATE);
    let mut dense = (class.make)(SAMPLE_RATE);
    for engine in [&mut sparse, &mut dense] {
        engine.set_param(crackle, 1.0);
        engine.set_param(mix, 1.0);
    }
    sparse.set_param(density, 0.1);
    dense.set_param(density, 1.0);
    let input = vec![0.0; 32_768];
    let sparse_energy: f32 = render(sparse.as_mut(), &input).iter().map(|x| x.abs()).sum();
    let dense_energy: f32 = render(dense.as_mut(), &input).iter().map(|x| x.abs()).sum();
    assert!(dense_energy > sparse_energy);
}

#[test]
fn age_changes_high_frequency_content() {
    let class = vinyl_class();
    let age = class.params.iter().find(|param| param.short == "AGE").unwrap().id;
    let mix = class.params.iter().find(|param| param.short == "MIX").unwrap().id;
    let mut new_record = (class.make)(SAMPLE_RATE);
    let mut old_record = (class.make)(SAMPLE_RATE);
    new_record.set_param(mix, 1.0);
    old_record.set_param(mix, 1.0);
    old_record.set_param(age, 1.0);
    let input = (0..4096).map(|i| (std::f32::consts::TAU * 12_000.0 * i as f32 / SAMPLE_RATE as f32).sin() * 0.5).collect::<Vec<_>>();
    let new_output = render(new_record.as_mut(), &input);
    let old_output = render(old_record.as_mut(), &input);
    assert_ne!(old_output, new_output);
}

#[test]
fn drive_changes_midrange_waveform_without_excessive_gain() {
    let class = vinyl_class();
    let drive = class.params.iter().find(|param| param.short == "DRIVE").unwrap().id;
    let mix = class.params.iter().find(|param| param.short == "MIX").unwrap().id;
    let input = (0..2048).map(|i| (std::f32::consts::TAU * 800.0 * i as f32 / SAMPLE_RATE as f32).sin() * 0.8).collect::<Vec<_>>();
    let mut clean = (class.make)(SAMPLE_RATE);
    let mut driven = (class.make)(SAMPLE_RATE);
    clean.set_param(mix, 1.0);
    driven.set_param(mix, 1.0);
    driven.set_param(drive, 1.0);
    let clean_output = render(clean.as_mut(), &input);
    let driven_output = render(driven.as_mut(), &input);
    assert_ne!(clean_output, driven_output);
    assert!(driven_output.iter().all(|sample| sample.abs() <= 1.0));
}

#[test]
fn zero_drive_leaves_the_wet_signal_clean() {
    for sample in [-1.0, -0.8, -0.25, 0.0, 0.25, 0.8, 1.0] {
        assert_eq!(drive_curve(sample, 0.0), sample);
    }
}

#[test]
fn maximum_drive_has_measurable_soft_clipping() {
    let input = (0..2048).map(|i| (std::f32::consts::TAU * 800.0 * i as f32 / SAMPLE_RATE as f32).sin() * 0.95).collect::<Vec<_>>();
    let output = input.iter().map(|&sample| drive_curve(sample, 1.0)).collect::<Vec<_>>();
    let error: f32 = output.iter().zip(&input).map(|(actual, original)| (actual - original).abs()).sum();
    assert!(error > 10.0, "maximum DRIVE should audibly reshape a strong signal: {error}");
    assert!(output.iter().all(|sample| sample.is_finite() && sample.abs() <= 1.0));
}

#[test]
fn native_registration_uses_a_stable_fx_identity() {
    let class = vinyl_class();
    assert_eq!(native::find(&class.cid).map(|found| found.name), Some("Vinyl Emulation"));
    assert_eq!(native::CLASSES.iter().filter(|candidate| candidate.name == "Vinyl Emulation").count(), 1);
    assert!(class.plugin_id().starts_with("DECKARD:VST3:FX:"));
}

#[test]
fn native_instance_state_round_trips_all_vinyl_parameters() {
    let class = vinyl_class();
    let mut saved = Instance::new(class, SAMPLE_RATE);
    for (index, param) in class.params.iter().enumerate() {
        saved.set_param(param.id, 0.1 + index as f64 * 0.09);
    }
    let state = saved.state();

    let mut restored = Instance::new(class, SAMPLE_RATE);
    restored.load(&state.component).unwrap();
    for (index, param) in class.params.iter().enumerate() {
        assert_eq!(restored.param_value(param.id), 0.1 + index as f64 * 0.09);
    }
}

#[test]
fn mix_changes_are_smoothed_across_samples() {
    let class = vinyl_class();
    let mix = class.params.iter().find(|param| param.short == "MIX").unwrap().id;
    let hiss = class.params.iter().find(|param| param.short == "HISS").unwrap().id;
    let mut engine = (class.make)(SAMPLE_RATE);
    engine.set_param(mix, 1.0);
    engine.set_param(hiss, 1.0);
    let _ = render(engine.as_mut(), &[0.0; 32]);
    engine.set_param(mix, 0.0);
    let mut left = [0.5; 1];
    let mut right = [0.5; 1];
    engine.process(&mut left, &mut right, &Transport::default());
    assert!(left[0].abs() < 0.5);
}
