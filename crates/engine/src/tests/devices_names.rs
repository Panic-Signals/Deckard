//! Sound cards found by the name settings keep, or by ALSA's id for the card.

use crate::devices::card_matches;

#[test]
fn a_card_is_found_by_name_or_id() {
    assert!(card_matches("Maschine Plus, USB Audio", "Maschine Plus, USB Audio", "Plus"));
    assert!(card_matches("Plus", "Maschine Plus, USB Audio", "Plus"));
    assert!(!card_matches("plus", "Maschine Plus, USB Audio", "Plus"));
    assert!(!card_matches("Other", "Maschine Plus, USB Audio", "Plus"));
}
