//! The pads' pictures (`pad_scope.rs`).

use super::*;

fn block(level: f32, frames: usize) -> Vec<f32> {
    (0..frames).flat_map(|f| if f % 2 == 0 { [level, level] } else { [-level / 2.0, -level / 2.0] }).collect()
}

#[test]
fn nothing_is_kept_until_a_group_is_watched() {
    let (mut scope, mut shown) = (PadScope::new(), Shown::default());
    scope.feed(0, 0, 0, &block(0.5, 64));
    assert!(!scope.publish(&mut shown, 64));
    assert!(shown.wave(0).iter().all(|&c| c == (0.0, 0.0)));
    assert_eq!(shown.group, None);
}

#[test]
fn a_watched_groups_sounds_scroll_left_as_time_passes() {
    let (mut scope, mut shown) = (PadScope::new(), Shown::default());
    shown.watch = Some(2);
    assert!(scope.publish(&mut shown, 0));
    assert_eq!(shown.group, Some(2));
    // Sound 3 plays for one column; another group's sound, and a pad past 16, don't count.
    scope.feed(2, 3, 0, &block(0.5, 256));
    scope.feed(1, 3, 0, &block(1.0, 256));
    scope.feed(2, 16, 0, &block(1.0, 256));
    scope.publish(&mut shown, 256);
    assert_eq!(shown.wave(3)[COLUMNS - 1], (-0.25, 0.5), "the column being filled is the newest");
    assert!(shown.wave(3)[..COLUMNS - 1].iter().all(|&c| c == (0.0, 0.0)));
    assert!(shown.wave(2).iter().all(|&c| c == (0.0, 0.0)), "its neighbour is silent");
    // Three columns of silence later it's three to the left.
    scope.publish(&mut shown, 256 + 3 * FRAMES);
    assert_eq!(shown.wave(3)[COLUMNS - 4], (-0.25, 0.5));
    assert_eq!(shown.wave(3).iter().filter(|&&c| c != (0.0, 0.0)).count(), 1);
    // Both of a sound's signals in one block widen the same column.
    scope.feed(2, 3, 2048, &block(0.2, 64));
    scope.feed(2, 3, 2048, &block(0.8, 64));
    scope.publish(&mut shown, 2112);
    assert_eq!(shown.wave(3)[COLUMNS - 1], (-0.4, 0.8));
    // After more than the picture's length, it's gone.
    scope.publish(&mut shown, 2112 + (COLUMNS as u64 + 1) * FRAMES);
    assert!(shown.wave(3).iter().all(|&c| c == (0.0, 0.0)));
}

#[test]
fn another_group_starts_from_nothing() {
    let (mut scope, mut shown) = (PadScope::new(), Shown::default());
    shown.watch = Some(0);
    scope.publish(&mut shown, 0);
    scope.feed(0, 0, 0, &block(0.5, 64));
    scope.publish(&mut shown, 64);
    shown.heads[0] = Some(7);
    shown.watch = Some(1);
    scope.publish(&mut shown, 128);
    assert!(shown.wave(0).iter().all(|&c| c == (0.0, 0.0)));
    assert_eq!((shown.group, shown.heads[0]), (Some(1), None));
    // A signal that isn't a number is left out.
    scope.feed(1, 0, 128, &[f32::NAN, 0.0]);
    scope.publish(&mut shown, 192);
    assert!(shown.wave(0).iter().all(|&c| c == (0.0, 0.0)));
    shown.watch = None;
    assert!(!scope.publish(&mut shown, 256));
}

/// A new engine's time starts again: the pictures carry on from where the old one's were.
#[test]
fn the_pictures_carry_on_into_a_new_engine() {
    let (mut scope, mut shown) = (PadScope::new(), Shown::default());
    shown.watch = Some(0);
    scope.publish(&mut shown, 100_000);
    scope.feed(0, 0, 100_000, &block(0.5, 256));
    scope.publish(&mut shown, 100_256);
    let before = shown.wave(0).to_vec();
    scope.continue_from(100_256, 0);
    scope.publish(&mut shown, 0);
    assert_eq!(shown.wave(0), before, "nothing starts again");
    scope.publish(&mut shown, 2 * FRAMES);
    assert_eq!(shown.wave(0)[COLUMNS - 3], (-0.25, 0.5), "and time goes on");
}

/// A time earlier than one already heard (a span mixed out of order) clears nothing.
#[test]
fn an_earlier_time_keeps_the_picture() {
    let (mut scope, mut shown) = (PadScope::new(), Shown::default());
    shown.watch = Some(0);
    scope.publish(&mut shown, 0);
    scope.feed(0, 0, 0, &block(0.5, 64));
    scope.feed(0, 0, 3 * FRAMES, &block(0.25, 64));
    scope.publish(&mut shown, 2 * FRAMES);
    scope.feed(0, 0, 2 * FRAMES, &block(0.75, 64));
    scope.publish(&mut shown, 3 * FRAMES);
    assert_eq!(shown.wave(0)[COLUMNS - 4], (-0.25, 0.5), "the first hit is still there");
    assert_eq!(shown.wave(0)[COLUMNS - 1], (-0.375, 0.75), "and the newest column has both");
}
