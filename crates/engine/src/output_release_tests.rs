//! A project left: its engine is let go, so nothing of it (sounds, effects' tails,
//! plug-ins) keeps the audio thread busy while the next project has none yet.

use std::time::{Duration, Instant};

use super::{Command, apply};

#[test]
fn releasing_takes_the_engine_off_the_audio_thread() {
    let p = crate::tests::project();
    let mut engine = Some(Box::new(crate::tests::click_engine_for(&p, 1000)));
    let back = apply(&mut engine, Command::Release, Instant::now(), Duration::from_millis(10), 1000.0, 1, false);
    assert!(engine.is_none(), "no engine plays");
    assert!(matches!(back, Some(Command::Play(_))), "the old one comes back to be freed off the audio thread");
    assert!(apply(&mut engine, Command::Release, Instant::now(), Duration::from_millis(10), 1000.0, 1, false).is_none(), "none: nothing");
}
