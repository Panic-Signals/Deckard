//! The pads' pictures on the MK3's Pad mode page (`pad_pictures.rs`).

use crate::pad_pictures::{kind, sample_wave, signal_wave};
use deckard_engine::pad_scope::COLUMNS;
use deckard_model::{PluginRef, SlotInfo, Sound};
use deckard_surface::pad_pictures::PadKind;

fn sound(slots: &[(&str, Option<&str>)]) -> Sound {
    let slot = |&(module, plugin): &(&str, Option<&str>)| SlotInfo {
        module: module.into(),
        plugin: plugin.map(|id| PluginRef { id: id.into(), ..Default::default() }),
        ..Default::default()
    };
    Sound { slots: slots.iter().map(slot).collect(), ..Default::default() }
}

#[test]
fn a_sound_is_what_its_first_slot_is() {
    assert_eq!(kind(&sound(&[("Sampler", None), ("Compressor", None)])), PadKind::Sample);
    assert_eq!(kind(&sound(&[("Kick", None)])), PadKind::Instrument);
    assert_eq!(kind(&sound(&[("PluginHost", Some("V:VST3:INSTR:1"))])), PadKind::Instrument);
    assert_eq!(kind(&sound(&[("PluginHost", Some("V:VST3:FX:1"))])), PadKind::Effect);
    assert_eq!(kind(&sound(&[("Compressor", None)])), PadKind::Effect);
    assert_eq!(kind(&sound(&[("AudioModule", None)])), PadKind::Other, "a loop: its signal, no icon");
    assert_eq!(kind(&sound(&[])), PadKind::Other);
}

#[test]
fn a_samples_wave_is_the_frames_it_plays_at_full_height() {
    // Silence, then a quarter-height ramp up over the second half.
    let frames: Vec<[f32; 2]> = (0..9600).map(|f| if f < 4800 { [0.0, 0.0] } else { [0.25 * (f - 4800) as f32 / 4800.0; 2] }).collect();
    let wave = sample_wave(&frames, 0, frames.len());
    assert_eq!(wave.len(), COLUMNS);
    assert!(wave[..COLUMNS / 2].iter().all(|&c| c == (0.0, 0.0)));
    assert!((wave[COLUMNS - 1].1 - 1.0).abs() < 1e-3, "the loudest reaches the top: {:?}", wave[COLUMNS - 1]);
    assert!(wave[COLUMNS * 3 / 4].1 > 0.4 && wave[COLUMNS * 3 / 4].1 < 0.6);
    // Only the frames played; a longer sample is sampled, not read whole.
    assert!(sample_wave(&frames, 0, 4800).iter().all(|&c| c == (0.0, 0.0)));
    assert!(sample_wave(&frames, 4800, 4800).is_empty() && sample_wave(&frames, 20_000, 30_000).is_empty());
    let long = vec![[0.5f32, -0.1]; 2_000_000];
    assert!(sample_wave(&long, 0, long.len()).iter().all(|&c| (c.1 - 1.0).abs() < 1e-6 && c.0 == 0.0));
    // Fewer frames than columns still fills every column.
    assert_eq!(sample_wave(&[[1.0, 1.0]; 10], 0, 10).len(), COLUMNS);
}

#[test]
fn a_quiet_signal_is_lifted() {
    assert_eq!(signal_wave(&[(-0.25, 0.25), (0.0, 4.0)]), [(-0.5, 0.5), (0.0, 1.0)]);
}

/// The pictures are made only while Pad mode's page shows: sixteen then, none before
/// or after.
#[test]
fn pictures_are_made_only_on_the_pad_mode_page() {
    use deckard_mk3::Event as Mk3;
    let mut app = crate::App::default();
    app.new_project();
    let mut press = |app: &mut crate::App, name: &'static str| {
        app.mk3_events(vec![Mk3::Button(name, true), Mk3::Button(name, false)], &mut Vec::new());
    };
    assert!(app.surface_view().pad_pictures.is_empty());
    assert!(!crate::pad_pictures::moving());
    press(&mut app, "BUTTON_PAD_MODE");
    assert_eq!(app.surface.page(), "pad_mode");
    let pictures = app.surface_view().pad_pictures;
    assert_eq!(pictures.len(), 16);
    // (A new project's sounds are empty: a flat line each, nothing moving.)
    assert!(pictures.iter().all(|p| p.kind == PadKind::Other && p.wave.len() == COLUMNS && p.head.is_none()));
    assert!(!crate::pad_pictures::moving());
    // Switched off in Preferences: none, and the engine stops watching.
    app.settings.pad_pictures = false;
    assert!(app.surface_view().pad_pictures.is_empty());
    app.settings.pad_pictures = true;
    assert_eq!(app.surface_view().pad_pictures.len(), 16);
    press(&mut app, "BUTTON_KEYBOARD");
    assert_ne!(app.surface.page(), "pad_mode");
    assert!(app.surface_view().pad_pictures.is_empty());
}

/// Pad pictures are on unless switched off, and the setting is kept.
#[test]
fn pad_pictures_are_on_unless_switched_off() {
    use crate::settings::Settings;
    let mut s = Settings::default();
    assert!(s.pad_pictures && Settings::parse("").pad_pictures, "a settings file from before");
    s.pad_pictures = false;
    assert!(!Settings::parse(&s.to_text()).pad_pictures);
}

/// The MK3's SETTINGS ▸ HARDWARE switches them too, and shows which way they are.
#[test]
fn the_mk3s_settings_page_switches_pad_pictures() {
    let mut app = crate::App::default();
    app.new_project();
    let shown = |app: &mut crate::App| app.settings_view().values.get("pad_pictures").cloned().unwrap_or_default();
    assert_eq!(shown(&mut app), "On");
    app.surface_act(deckard_surface::Action::Setting("pad_pictures", 0, -1));
    assert!(!app.settings.pad_pictures);
    assert_eq!(shown(&mut app), "Off");
    app.surface_act(deckard_surface::Action::Setting("pad_pictures", 0, 1));
    assert!(app.settings.pad_pictures);
}
