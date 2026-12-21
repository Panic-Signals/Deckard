//! Group sound auto-color: each sound gets one of the 16 palette colours.

use crate::layout::sound_colors::auto_color;
use crate::tests::blank_harness;
use eframe::egui;

#[test]
fn auto_color_maps_sound_index_to_palette() {
    assert_eq!(auto_color(0), egui::Color32::from_rgb(0xFF, 0x42, 0x3E));
    assert_eq!(auto_color(1), egui::Color32::from_rgb(0xFF, 0x74, 0x42));
    assert_eq!(auto_color(15), egui::Color32::from_rgb(0xFF, 0x48, 0x80));
    assert_eq!(auto_color(16), auto_color(0));
}

fn render(mut h: egui_kittest::Harness<'static, crate::App>) {
    h.run_steps(5);
}

#[test]
fn group_sound_auto_color_renders_in_main_views() {
    for auto in [false, true] {
        let mut h = blank_harness(false);
        h.state_mut().settings.group_sound_auto_color = auto;
        render(h);

        let mut h = blank_harness(false);
        h.state_mut().settings.group_sound_auto_color = auto;
        h.state_mut().piano_roll = true;
        render(h);

        let mut h = blank_harness(false);
        h.state_mut().settings.group_sound_auto_color = auto;
        h.state_mut().sampling_open = true;
        render(h);

        let mut h = blank_harness(false);
        h.state_mut().settings.group_sound_auto_color = auto;
        h.state_mut().mixer = true;
        h.state_mut().mixer_sounds = true;
        render(h);

        let mut h = blank_harness(false);
        h.state_mut().settings.group_sound_auto_color = auto;
        h.state_mut().mixer = true;
        h.state_mut().mixer_sounds = false;
        render(h);
    }
}
