//! Sound cards found by the name settings keep, or by ALSA's id for the card.

use crate::devices::card_matches;

#[test]
fn a_card_is_found_by_name_or_id() {
    assert!(card_matches("Maschine Plus, USB Audio", "Maschine Plus, USB Audio", "Plus"));
    assert!(card_matches("Plus", "Maschine Plus, USB Audio", "Plus"));
    assert!(!card_matches("plus", "Maschine Plus, USB Audio", "Plus"));
    assert!(!card_matches("Other", "Maschine Plus, USB Audio", "Plus"));
}

/// The interface's own inputs; on Windows its other half; none for a computer's speakers
/// (the system's default input is used then).
#[test]
fn an_interfaces_input_is_found() {
    use crate::devices::input_with;
    let inputs = [("MacBook Pro Microphone", 1), ("UltraLite-mk5", 18), ("Microphone (Webcam)", 1), ("Line (UMC204HD 192k)", 4)]
        .map(|(n, c)| (n.to_string(), c));
    assert_eq!(input_with("UltraLite-mk5", &inputs).as_deref(), Some("UltraLite-mk5"));
    assert_eq!(input_with("Speakers (UMC204HD 192k)", &inputs).as_deref(), Some("Line (UMC204HD 192k)"));
    assert_eq!(input_with("MacBook Pro Speakers", &inputs), None);
}
