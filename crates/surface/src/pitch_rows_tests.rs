//! Keyboard mode's pitch rows on the screens (lib/pitch_rows.lua): every pitch, or
//! folded to the scale when the software's piano roll is (Fold to Scale), with the rows
//! out of the scale shaded.

use std::time::Instant;

use super::*;
use crate::tests_support::view;

/// `code`'s value, the scripts seeing `v`, with `r` the rows and `s` the state.
fn eval<T: mlua::FromLuaMulti>(s: &Surface, v: &View, code: &str) -> T {
    let code = format!("local r, s = require('lib.pitch_rows'), deckard.state()\n{code}");
    s.with(v, None, |run| run.lua.load(code).eval::<T>()).unwrap().0.unwrap()
}

/// C major from C3 (Main's second scale).
fn c_major() -> View {
    let mut v = view();
    (v.scale_root, v.scale_bank, v.scale_kind) = (60, 0, 1);
    v
}

fn note(v: &View, pitch: i64) -> NoteView {
    NoteView {
        sound: v.sound,
        position: 0,
        length: 240,
        pitch,
        velocity: 100,
        probability: 100,
        selected: false,
        ratchet: Default::default(),
    }
}

/// The pitches on rows 1..=n from `high`.
fn shown(s: &Surface, v: &View, high: i64, n: usize) -> Vec<i64> {
    eval(s, v, &format!("local out = {{}} for i = 1, {n} do out[i] = r.pitch(s, {high}, 24, i) end return out"))
}

#[test]
fn unfolded_every_pitch_has_a_row() {
    let (s, v) = (Surface::new(), c_major());
    assert_eq!(shown(&s, &v, 72, 4), [72, 71, 70, 69]);
    let (row, out, inside): (i64, bool, bool) = eval(&s, &v, "return r.row(s, 72, 24, 70), r.in_scale(s, 70), r.in_scale(s, 69)");
    assert_eq!((row, out, inside), (3, false, true), "B♭ out of C major, A in it");
    let up: i64 = eval(&s, &v, "return r.scroll(s, 72, 1, 24)");
    assert_eq!(up, 73, "a semitone a step");
    let chromatic: bool = eval(&s, &view(), "return r.in_scale(s, 70)");
    assert!(chromatic, "every pitch is in Chromatic");
}

#[test]
fn folded_rows_are_the_scale_and_the_notes_played() {
    let (s, mut v) = (Surface::new(), c_major());
    v.scale_fold = true;
    assert_eq!(shown(&s, &v, 72, 5), [72, 71, 69, 67, 65]);
    let (up, below): (i64, i64) = eval(&s, &v, "return r.scroll(s, 72, 1, 24), r.top(s, 70, 24)");
    assert_eq!((up, below), (74, 69), "a step is the scale's; a pitch not shown starts at the next one under it");
    // A note out of the scale keeps its row, so it isn't hidden.
    v.notes = vec![note(&v, 70)];
    assert_eq!(shown(&s, &v, 72, 4), [72, 71, 70, 69]);
    let centred: i64 = eval(&s, &v, "return r.centred(s, 4)");
    assert_eq!(centred, 72, "two rows over the note, two under");
}

/// Count the pixels of the out-of-scale shade on the right screen.
fn red(s: &Surface, v: &View) -> usize {
    let p = s.picture(v);
    (0..272).flat_map(|y| (480..960).map(move |x| y * 960 + x)).filter(|&i| p[i] == [58, 22, 22, 255]).count()
}

/// Step mode's and the Events page's piano rolls shade the rows out of the scale, as
/// the software's does; folded, there are none.
#[test]
fn step_and_events_shade_rows_out_of_the_scale() {
    let (mut s, mut v) = (Surface::new(), c_major());
    let now = Instant::now();
    for b in ["BUTTON_KEYBOARD", "BUTTON_STEP"] {
        s.event(&Event::Button(b, true), &v, now);
        s.event(&Event::Button(b, false), &v, now);
    }
    assert!(red(&s, &v) > 1000, "Step's Keyboard mode: {}", red(&s, &v));
    assert_eq!(red(&s, &view()), 0, "Chromatic: every row is in it");
    v.scale_fold = true;
    assert_eq!(red(&s, &v), 0, "folded: only the scale's rows");
    v.scale_fold = false;
    s.event(&Event::Button("BUTTON_STEP", true), &v, now);
    s.event(&Event::Button("BUTTON_STEP", false), &v, now);
    s.event(&Event::Button("BUTTON_EVENTS", true), &v, now);
    assert!(red(&s, &v) > 1000, "the Events page's: {}", red(&s, &v));
}

/// Count the pixels of a lit row's shade (a fifth of the sound's colour) on the right screen.
fn lit(s: &Surface, v: &View) -> usize {
    let p = s.picture(v);
    (0..272).flat_map(|y| (480..960).map(move |x| y * 960 + x)).filter(|&i| p[i] == [50, 20, 10, 255]).count()
}

/// A pitch played (held down, or just started) lights its row in Step mode's and the
/// Events page's piano rolls, in the sound's colour, as the software's does.
#[test]
fn a_pitch_played_lights_its_row() {
    let (mut s, mut v) = (Surface::new(), view());
    let (g, n) = (v.group, v.sound);
    v.groups[g].sounds[n].rgb = [250, 100, 50];
    let now = Instant::now();
    for b in ["BUTTON_KEYBOARD", "BUTTON_STEP"] {
        s.event(&Event::Button(b, true), &v, now);
        s.event(&Event::Button(b, false), &v, now);
    }
    assert_eq!(lit(&s, &v), 0, "nothing played");
    v.groups[g].sounds[n].held = vec![60];
    assert!(lit(&s, &v) > 100, "held: {}", lit(&s, &v));
    v.groups[g].sounds[n].held.clear();
    v.groups[g].sounds[n].hits = vec![60];
    assert!(lit(&s, &v) > 100, "just started: {}", lit(&s, &v));
    s.event(&Event::Button("BUTTON_STEP", true), &v, now);
    s.event(&Event::Button("BUTTON_STEP", false), &v, now);
    s.event(&Event::Button("BUTTON_EVENTS", true), &v, now);
    assert!(lit(&s, &v) > 100, "the Events page's: {}", lit(&s, &v));
}
