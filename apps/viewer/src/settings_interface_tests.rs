//! One audio interface: DECKARD's inputs are the inputs of the interface it plays
//! through, as Maschine has it.

use crate::settings::Settings;

#[test]
fn the_interface_brings_its_inputs() {
    let mut s = Settings::default();
    s.set_output_device(Some("UltraLite-mk5".into()));
    assert_eq!(s.input_device_in_use().as_deref(), Some("UltraLite-mk5"));
    s.input_aliases[0] = "Moog".into();
    s.set_output_device(Some("Dock".into()));
    assert_eq!(s.input_device_in_use().as_deref(), Some("Dock"));
    assert_eq!(s.input_aliases[0], "", "another interface, its own inputs");
    s.set_output_device(Some("UltraLite-mk5".into()));
    assert_eq!(s.input_aliases[0], "Moog", "each interface keeps its inputs' names");
    // System default: the system's own input.
    s.set_output_device(None);
    assert_eq!(s.input_device_in_use(), None);
}

/// Settings from before could name another device for the inputs: the interface's are
/// used instead, and it isn't written again.
#[test]
fn an_input_device_saved_before_is_left_out() {
    let s = Settings::parse("input_device = Kensington\noutput_device = UltraLite-mk5\n");
    assert_eq!(s.input_device_in_use().as_deref(), Some("UltraLite-mk5"));
    assert!(!s.to_text().contains("input_device"));
}

/// The interface the Maschine+ plays through for now isn't the one chosen: that stays saved.
#[test]
fn an_interface_used_for_now_isnt_saved() {
    let mut s = Settings::default();
    s.set_output_device(Some("UltraLite-mk5".into()));
    s.use_output_device(Some("Plus".into()));
    s.use_output_device(Some("Dock".into()));
    assert_eq!(s.output_device_in_use().as_deref(), Some("Dock"));
    assert_eq!(Settings::parse(&s.to_text()).output_device.as_deref(), Some("UltraLite-mk5"));
    s.set_output_device(Some("Dock".into()));
    assert_eq!(Settings::parse(&s.to_text()).output_device.as_deref(), Some("Dock"), "chosen now");
    let mut none = Settings::default();
    none.use_output_device(Some("Plus".into()));
    assert_eq!(Settings::parse(&none.to_text()).output_device, None, "none chosen, none saved");
}
