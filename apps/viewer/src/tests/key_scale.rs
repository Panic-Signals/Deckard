//! The scale follows an analysed sample's key (`key_scale.rs`).

use super::*;
use crate::key_scale::scale_of;
use deckard_model::new_sampler::ZoneMeta;

/// A zone found in the key of `tonic`.
fn key(tonic: u8, minor: bool) -> ZoneMeta {
    ZoneMeta { root: Some(tonic), key_minor: Some(minor), ..Default::default() }
}

#[test]
fn a_key_is_mains_major_or_minor_on_the_nearest_tonic() {
    let names = deckard_lua_host::api::scales::scale_names(0);
    assert_eq!((names[1], names[2]), ("Major", "Minor"));
    // A minor, whichever A was heard (A0 here): from C3, the A below (3 down, not 9 up).
    assert_eq!(scale_of(&key(33, true), 60), Some((57, 0, 2)));
    // F# is as far either way: the lower. G is nearer above.
    assert_eq!(scale_of(&key(66, false), 60), Some((54, 0, 1)));
    assert_eq!(scale_of(&key(43, false), 62), Some((67, 0, 1)));
    // The same note stays; the ends of MIDI's range stay in it.
    assert_eq!(scale_of(&key(0, true), 60), Some((60, 0, 2)));
    assert_eq!(scale_of(&key(11, true), 0), Some((11, 0, 2)));
    assert_eq!(scale_of(&key(0, true), 127), Some((120, 0, 2)));
}

#[test]
fn a_single_note_or_a_guessed_key_sets_no_scale() {
    assert_eq!(scale_of(&ZoneMeta { root: Some(57), ..Default::default() }, 60), None, "a root, no key");
    assert_eq!(scale_of(&ZoneMeta { root_guess: true, ..key(57, true) }, 60), None, "only a guess");
    assert_eq!(scale_of(&ZoneMeta::default(), 60), None);
}

/// The focused sound's sample sets the scale; another sound's doesn't.
#[test]
fn the_scale_goes_to_the_focused_sounds_key() {
    let mut h = blank_harness(false);
    let (g, s) = (h.state().group, h.state().sound);
    h.state_mut().scale = (60, 0, 0);
    h.state_mut().scale_to_key(g, s + 1, &key(57, true));
    assert_eq!(h.state().scale, (60, 0, 0), "another sound's sample");
    h.state_mut().scale_to_key(g, s, &key(57, true));
    assert_eq!(h.state().scale, (57, 0, 2), "A minor, the A under C3");
    h.state_mut().scale_to_key(g, s, &ZoneMeta { root: Some(40), ..Default::default() });
    assert_eq!(h.state().scale, (57, 0, 2), "a sample with no key leaves it");
}
