use super::{Dir, known_caps};

/// A device DECKARD itself plays through answers "busy" when asked again: it's listed
/// with the channels it had, not with none (Settings had nothing to route to).
#[test]
fn a_device_in_use_keeps_its_channels() {
    let hw = "hw:test-motu";
    assert_eq!(known_caps(hw, Dir::Out, Ok((48000, 22))), Ok((48000, 22)));
    assert_eq!(known_caps(hw, Dir::Out, Err("busy".into())), Ok((48000, 22)));
    // Its inputs are their own.
    assert_eq!(known_caps(hw, Dir::In, Err("busy".into())), Err("busy".into()));
    assert_eq!(known_caps("hw:never-seen", Dir::Out, Err("busy".into())), Err("busy".into()));
}
