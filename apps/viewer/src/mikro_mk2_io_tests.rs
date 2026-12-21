use crate::mikro_mk2_io::{MikroMk2Io, PadFlash, Shared, hit, pad_map_index, release, repeat_pressure_velocity};
use deckard_mikro_mk2::{Event, Screen, leds::Leds};
use deckard_surface::device::{Device, PadMap, PadNotes};
use std::time::Instant;

fn route() -> PadMap {
    let mut pads = vec![Vec::new(); 64];
    pads[pad_map_index(1)] = vec![(2, 3, 64)];
    PadMap { pads, velocity: 77, fixed_velocity: false, pad_velocities: vec![None; 64] }
}

fn app_with_device() -> crate::App {
    let mut app = crate::App::default();
    app.new_project();
    let view = app.surface_view();
    let mut device = Device::new(crate::mikro_mk2_io::DEVICE, None);
    assert_eq!(device.error(), None);
    device.open(&view, Instant::now());
    app.mikro_mk2_device = Some(device);
    app
}

#[test]
fn app_dispatches_mk2_buttons_encoder_pads_and_pressure() {
    let mut app = app_with_device();
    let now = Instant::now();
    let (leds, _screen, route) = app.mikro_mk2_events(
        vec![
            Event::Button("BUTTON_PAD_MODE", true),
            Event::Button("BUTTON_PAD_MODE", false),
            Event::EncoderTurn(1),
            Event::PadOn(1, 0.8),
            Event::PadPressure(1, 0.7),
            Event::PadOff(1),
        ],
        now,
    );
    assert_eq!(app.mikro_mk2_error, None);
    assert_eq!(route.pads.len(), 64);
    assert!(leds.as_bytes().iter().any(|&level| level != 0));
}

#[test]
fn app_mk2_events_without_a_device_are_safe() {
    let mut app = crate::App::default();
    app.new_project();
    let (leds, screen, route) = app.mikro_mk2_events(vec![Event::EncoderTurn(1)], Instant::now());
    assert!(leds.as_bytes().iter().all(|&level| level == 0));
    assert_eq!(screen.bytes, Screen::default().bytes);
    assert!(route.pads.is_empty());
}

#[test]
fn app_sync_disconnects_and_connects_the_mk2_script() {
    let ctx = eframe::egui::Context::default();
    let mut app = crate::App::default();
    app.new_project();
    app.mikro_mk2 = Some(MikroMk2Io::detached());
    app.mikro_mk2_sync(&ctx, true);
    assert!(app.mikro_mk2_device.is_none());

    app.mikro_mk2 = Some(MikroMk2Io::test_connected(vec![Event::Button("BUTTON_PAD_MODE", true)], vec![(0, 0, 60, 100)]));
    app.mikro_mk2_sync(&ctx, false);
    assert!(app.mikro_mk2_device.is_some());
    assert_eq!(app.mikro_mk2_error, None);
}

#[test]
fn pad_indices_cover_the_four_by_four_hardware_layout() {
    assert_eq!(pad_map_index(1), 24);
    assert_eq!(pad_map_index(4), 27);
    assert_eq!(pad_map_index(13), 0);
    assert_eq!(pad_map_index(16), 3);
    assert_eq!(pad_map_index(0), 0);
    assert_eq!(pad_map_index(17), 0);
}

#[test]
fn hit_uses_route_overrides_fixed_velocity_and_pressure() {
    let r = route();
    assert_eq!(hit(Some(&r), 1, 0.5, 0), (vec![(2, 3, 64)], 90));

    let mut fixed = r.clone();
    fixed.fixed_velocity = true;
    assert_eq!(hit(Some(&fixed), 1, 0.5, 0).1, 77);

    let mut sixteen = r;
    sixteen.pad_velocities[pad_map_index(1)] = Some(101);
    assert_eq!(hit(Some(&sixteen), 1, 0.5, 0).1, 101);
    assert!(hit(None, 1, 0.0, 0).1 >= 1);
}

#[test]
fn repeat_pressure_skips_fixed_and_sixteen_velocity_routes() {
    let r = route();
    assert!(repeat_pressure_velocity(Some(&r), 1, 0.75, 0).is_some());

    let mut fixed = r.clone();
    fixed.fixed_velocity = true;
    assert_eq!(repeat_pressure_velocity(Some(&fixed), 1, 0.75, 0), None);

    fixed.fixed_velocity = false;
    fixed.pad_velocities[pad_map_index(1)] = Some(99);
    assert_eq!(repeat_pressure_velocity(Some(&fixed), 1, 0.75, 0), None);
}

#[test]
fn pad_flash_preserves_script_colours_and_flashes_release() {
    let mut base = Leds::blank();
    base.set_pad_rgb(1, 10, 20, 30);
    let mut flash = PadFlash::default();
    flash.on_script_leds(base.clone());
    flash.on_pad(1, true);
    let pad_bytes = 30 + 12 * 3;
    assert_eq!(&flash.leds().as_bytes()[pad_bytes..pad_bytes + 3], &[10, 20, 30]);
    flash.on_pad(1, false);
    assert_eq!(&flash.leds().as_bytes()[pad_bytes..pad_bytes + 3], &[10, 20, 30]);
    flash.on_pad(0, true);
    flash.on_pad(17, false);
}

#[test]
fn detached_io_queues_state_and_shutdown_frame() {
    let io = MikroMk2Io::detached();
    assert!(!io.connected());
    assert!(io.take_events().is_empty());
    assert!(io.take_pending().is_empty());
    io.set_enabled(true);
    io.set_velocity_scaling(3);
    io.set_route(route());
    assert_eq!(io.keyboard_key(3), Some(64));
    io.set_leds(Leds::blank());
    io.set_screen(Screen::new());
    io.shut_down();
    assert!(io.queued_screen().is_none());
}

#[test]
fn io_accessors_track_routes_notes_outputs_and_shutdown() {
    let io = MikroMk2Io::test_connected(vec![Event::EncoderTurn(1)], vec![(0, 0, 60, 90)]);
    assert!(io.connected());
    assert_eq!(io.take_events(), vec![Event::EncoderTurn(1)]);
    assert!(io.take_events().is_empty());
    assert_eq!(io.take_pending(), vec![(0, 0, 60, 90)]);
    assert!(io.take_pending().is_empty());

    io.set_velocity_scaling(-2);
    io.set_route(route());
    assert_eq!(io.keyboard_key(3), Some(64));
    assert_eq!(io.active_pitches(0, 3), Vec::<i64>::new());
    assert!(io.last_used().is_none());
    io.set_leds(Leds::blank());
    io.set_screen(Screen::new());
    io.shut_down();
    assert!(!io.closed());
}

#[test]
fn io_accessors_handle_missing_routes_and_route_changes() {
    let io = MikroMk2Io::detached();
    assert_eq!(io.keyboard_key(3), None);
    assert!(io.active_pitches(0, 0).is_empty());
    io.set_route(route());
    assert!(io.last_used().is_none());
    let mut changed = route();
    changed.pads[pad_map_index(1)] = vec![(4, 5, 65)];
    io.set_route(changed);
    assert!(io.last_used().is_some());
    assert_eq!(io.keyboard_key(5), Some(65));
    assert_eq!(io.keyboard_key(99), None);
}

#[test]
fn pad_flash_updates_base_only_for_released_pads() {
    let mut first = Leds::blank();
    first.set_pad_rgb(1, 1, 2, 3);
    let mut flash = PadFlash::default();
    flash.on_script_leds(first);
    flash.on_pad(1, true);
    let mut second = Leds::blank();
    second.set_pad_rgb(1, 9, 8, 7);
    second.set_pad_rgb(2, 6, 5, 4);
    flash.on_script_leds(second);
    let output = flash.leds();
    let p1 = 30 + 12 * 3;
    let p2 = 30 + 13 * 3;
    assert_eq!(&output.as_bytes()[p1..p1 + 3], &[9, 8, 7]);
    assert_eq!(&output.as_bytes()[p2..p2 + 3], &[6, 5, 4]);
}

#[test]
fn release_clears_active_notes_without_an_engine() {
    let mut shared = Shared::default();
    shared.active.insert((1, 2, 60));
    let mut sounding: Vec<PadNotes> = vec![vec![(1, 2, 60)], Vec::new()];
    release(&mut shared, &mut sounding);
    assert!(shared.active.is_empty());
    assert!(sounding.iter().all(Vec::is_empty));
}

#[test]
fn event_coalescing_keeps_order() {
    let events = vec![Event::PadOn(1, 0.5), Event::PadOff(1)];
    assert_eq!(crate::mikro_mk2_io::coalesced(events.clone()), events);
}
