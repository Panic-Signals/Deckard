//! Peeking, parking, and what an instance hears while it's busy.

use crate::held::{self, NOTE_LATE};
use crate::native::{Class, Engine, Param};
use crate::{Plugin, Shared, Transport, Why};
use std::cell::RefCell;
use std::time::{Duration, Instant};

thread_local! {
    /// What the test engine heard, on the thread that gave it to it.
    static HEARD: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn heard() -> Vec<String> {
    HEARD.with(|h| std::mem::take(&mut *h.borrow_mut()))
}

struct Ear;
impl Engine for Ear {
    fn set_param(&mut self, id: u32, value: f64) {
        HEARD.with(|h| h.borrow_mut().push(format!("param {id} {value}")));
    }
    fn note_on(&mut self, pitch: u8, velocity: u8) {
        HEARD.with(|h| h.borrow_mut().push(format!("on {pitch} {velocity}")));
    }
    fn note_off(&mut self, pitch: u8) {
        HEARD.with(|h| h.borrow_mut().push(format!("off {pitch}")));
    }
    fn reset(&mut self) {
        HEARD.with(|h| h.borrow_mut().push("reset".into()));
    }
    fn process(&mut self, _: &mut [f32], _: &mut [f32], _: &Transport) {}
}

static PARAMS: [Param; 1] = [Param { id: 7, name: "Level", short: "LEVEL", default: 0.5, steps: 0, centred: false }];
static EAR: Class = Class {
    cid: [0xEA; 16],
    name: "Ear",
    instrument: true,
    params: &PARAMS,
    pages: &[],
    make: |_| Box::new(Ear),
    scope: false,
    live_only: false,
};

fn ear() -> Shared {
    let id = crate::PluginId::parse(&EAR.plugin_id(), EAR.name).unwrap();
    let p = Plugin::native(&EAR, id, EAR.name, 48_000.0).shared();
    heard();
    p
}

/// Parked, the audio thread stands aside at once (no 200 µs wait), and says why; given
/// back, it has the instance again.
#[test]
fn the_audio_thread_stands_aside_for_a_parked_instance_at_once() {
    let p = ear();
    let parked = p.park(Why::LoadState);
    assert_eq!(p.parked(), Some(Why::LoadState));
    let started = Instant::now();
    assert!(p.try_audio().is_err());
    assert!(p.try_audio_now().is_err());
    assert!(started.elapsed() < Duration::from_micros(150), "waited {:?}", started.elapsed());
    drop(parked);
    assert_eq!(p.parked(), None);
    assert!(p.try_audio().is_ok());
}

/// Notes, releases and a knob of one of DECKARD's own that come while it's parked reach it,
/// in order, before its next block; a note-on that waited is counted as late.
#[test]
fn events_for_a_parked_instance_reach_it_in_order_when_it_is_given_back() {
    let p = ear();
    let (_, late_before) = held::note_counts();
    let parked = p.park(Why::LoadState);
    assert!(p.audio_note_on(60, 100));
    p.audio_note_off(60);
    assert!(p.audio_note_on(60, 90), "the same pitch again");
    p.set_param_soon(7, 0.25);
    assert!(heard().is_empty(), "nothing yet");
    drop(parked);
    drop(p.try_audio().unwrap());
    assert_eq!(heard(), ["on 60 100", "off 60", "on 60 90", "param 7 0.25"]);
    assert!(held::note_counts().1 >= late_before + 2);
}

/// A note-on that waited longer than [`NOTE_LATE`] would sound out of time: it's dropped
/// and counted (its release, arriving after, finds nothing held).
#[test]
fn a_note_that_waited_too_long_is_dropped_and_counted() {
    let p = ear();
    let (dropped_before, _) = held::note_counts();
    let parked = p.park(Why::LoadState);
    p.audio_note_on(64, 100);
    p.audio_note_off(64);
    std::thread::sleep(NOTE_LATE + Duration::from_millis(10));
    drop(parked);
    drop(p.try_audio().unwrap());
    assert!(heard().is_empty(), "nothing sounded");
    assert!(held::note_counts().0 > dropped_before);
}

/// A free instance hears its notes and knobs at once.
#[test]
fn a_free_instance_hears_at_once() {
    let p = ear();
    assert!(p.audio_note_on(48, 80));
    p.set_param_soon(7, 0.75);
    assert_eq!(heard(), ["on 48 80", "param 7 0.75"]);
}

/// A hold over [`held::LONG_HOLD`] is kept, with why and where.
#[test]
fn a_long_hold_is_kept_with_why_and_where() {
    let p = ear();
    let parked = p.park(Why::Library);
    std::thread::sleep(Duration::from_millis(3));
    drop(parked);
    let holds = crate::take_long_holds();
    let hold = holds.iter().find(|h| h.name == "Ear" && h.why == Some(Why::Library)).expect("kept");
    assert!(hold.held >= Duration::from_millis(3));
    assert!(hold.at.file().ends_with("held_tests.rs"));
    assert!(hold.to_string().contains("Ear parked to let a library or preset at it for"), "{hold}");
}

/// Whether it holds a state is told without taking it.
#[test]
fn chunk_is_follows_loads_and_saves_without_taking_the_instance() {
    let p = ear();
    assert!(p.chunk_is(&[]), "made with nothing");
    let chunk = p.peek_wait().save_chunk();
    assert!(!p.chunk_is(&chunk));
    p.peek_wait().mark_saved(chunk.clone());
    let _audio = p.peek_wait();
    assert!(p.chunk_is(&chunk));
}
