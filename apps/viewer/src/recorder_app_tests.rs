//! Sampling ▸ RECORD's App source: recording another application's audio.

use crate::layout::sampling::{RecParam, RecStatus};
use crate::recorder::{Clock, Finished, Recorder, SOURCE_APP, SOURCES, StartWith, THRESHOLD_OFF};
use deckard_app_capture::{AppId, AppInfo, Format, Target};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

fn with() -> StartWith<'static> {
    StartWith {
        output: None,
        device: None,
        routing: &[],
        inputs: Default::default(),
        clock: Clock { tempo: 120.0, ..Clock::default() },
        dir: PathBuf::new(),
        stem: String::new(),
        focus: (0, 0),
    }
}

fn spotify() -> AppInfo {
    AppInfo { id: AppId("spotify".into()), name: "Spotify".into() }
}

fn app_source() -> Recorder {
    let mut r = Recorder::new();
    r.view.set(RecParam::Source, SOURCE_APP as i64);
    r
}

fn ok_44k(_: &Target) -> Result<Format, String> {
    Ok(Format { rate: 44_100, channels: 2 })
}

#[test]
fn source_cycles_through_app() {
    let mut r = Recorder::new();
    r.view.set(RecParam::Source, 3);
    assert_eq!(r.view.source, 3);
    r.view.set(RecParam::Source, 9);
    assert_eq!(r.view.source, 3);
    assert_eq!(SOURCES[3], "App");
    assert_eq!(SOURCE_APP, 3);
}

#[test]
fn auto_cannot_start_with_app() {
    let mut r = app_source();
    r.view.set(RecParam::Mode, 3);
    r.view.auto.midi_to = Some("x".into());
    assert!(!r.can_start());
}

#[test]
fn all_apps_is_first_and_minus_one() {
    let mut r = app_source();
    r.view.apps = vec![spotify()];
    assert_eq!(r.app_choices(), (vec!["All apps".to_string(), "Spotify".to_string()], 0, vec![-1, 0]));
    r.view.set(RecParam::App, 0);
    assert_eq!(r.view.app, Some(AppId("spotify".into())));
    assert_eq!(r.app_choices().1, 1);
    r.view.set(RecParam::App, -1);
    assert_eq!(r.view.app, None);
}

#[test]
fn a_chosen_app_that_left_the_list_stays_choosable() {
    let mut r = app_source();
    r.view.app = Some(AppId("spotify".into()));
    r.view.apps = vec![];
    let (labels, at, values) = r.app_choices();
    assert_eq!(labels, vec!["All apps".to_string(), "spotify".to_string()]);
    assert_eq!(at, 1);
    // Turning to it keeps it chosen.
    r.view.set(RecParam::App, values[1]);
    assert_eq!(r.view.app, Some(AppId("spotify".into())));
}

#[test]
fn mono_goes_to_both_sides_and_extra_channels_are_dropped() {
    let r = app_source();
    r.recording.store(true, SeqCst);
    (r.app_sink(1))(&[0.5, -0.25]);
    assert_eq!(*r.incoming.lock().unwrap(), vec![[0.5, 0.5], [-0.25, -0.25]]);
    r.incoming.lock().unwrap().clear();
    (r.app_sink(4))(&[0.1, 0.2, 0.3, 0.4]);
    assert_eq!(*r.incoming.lock().unwrap(), vec![[0.1, 0.2]]);
}

#[test]
fn nothing_is_kept_while_not_recording() {
    let r = app_source();
    (r.app_sink(2))(&[0.5, 0.5]);
    assert!(r.incoming.lock().unwrap().is_empty());
}

#[test]
fn app_audio_never_reaches_the_monitor() {
    let mut r = app_source();
    r.view.set(RecParam::Monitor, 1);
    assert!(!r.monitoring());
    r.with_app_opener(ok_44k);
    assert_eq!(r.open_app(&with()), Ok(44_100));
    r.view.set(RecParam::Source, 0);
    assert!(r.monitoring());
}

static FAILING_OPENS: AtomicUsize = AtomicUsize::new(0);

fn failing(_: &Target) -> Result<Format, String> {
    FAILING_OPENS.fetch_add(1, SeqCst);
    Err("App capture needs macOS 14.2 or later".into())
}

#[test]
fn a_failing_open_reports_once_and_the_meter_does_not_retry() {
    let mut r = app_source();
    r.with_app_opener(failing);
    r.meter(true, with());
    r.meter(true, with());
    assert_eq!(r.view.error.as_deref(), Some("App capture needs macOS 14.2 or later"));
    assert_eq!(FAILING_OPENS.load(SeqCst), 1);
}

static OPENED: Mutex<Vec<Target>> = Mutex::new(Vec::new());

fn recording_targets(t: &Target) -> Result<Format, String> {
    OPENED.lock().unwrap().push(t.clone());
    Ok(Format { rate: 48_000, channels: 2 })
}

#[test]
fn turning_app_reopens_the_meter() {
    let mut r = app_source();
    r.with_app_opener(recording_targets);
    r.view.apps = vec![spotify()];
    r.meter(true, with());
    r.meter(true, with());
    r.view.set(RecParam::App, 0);
    r.meter(true, with());
    assert_eq!(*OPENED.lock().unwrap(), vec![Target::All, Target::App(AppId("spotify".into()))]);
}

#[test]
fn detect_off_records_silence_then_audio_into_a_take() {
    let mut r = app_source();
    r.with_app_opener(ok_44k);
    r.view.set(RecParam::Mode, 0);
    r.view.threshold = THRESHOLD_OFF - 1.0;
    r.start(with());
    assert_eq!(r.view.error, None);
    assert_eq!(r.view.status, RecStatus::Recording);
    let mut sink = r.app_sink(2);
    sink(&vec![0.0; 4_410 * 2]);
    sink(&vec![0.5; 4_410 * 2]);
    let clock = Clock { tempo: 120.0, ..Clock::default() };
    assert!(r.poll(None, clock).is_none());
    let Some(Finished::Take { sample, channels, mode, .. }) = r.stop(None, clock) else { panic!("a take") };
    assert_eq!((sample.frames.len(), sample.rate, channels, mode), (8_820, 44_100, 2, 0));
    assert_eq!(sample.frames[0], [0.0, 0.0]);
    assert_eq!(sample.frames[8_819], [0.5, 0.5]);
    assert_eq!(r.view.status, RecStatus::Idle);
}

#[test]
fn waiting_text_names_the_app_until_it_is_live() {
    let mut r = app_source();
    r.with_app_opener(ok_44k);
    r.view.app = Some(AppId("spotify".into()));
    r.view.apps = vec![];
    r.view.set(RecParam::Mode, 0);
    r.view.threshold = -12.0;
    r.start(with());
    assert_eq!(r.view.status, RecStatus::Waiting);
    assert_eq!(r.waiting_for().as_deref(), Some("Waiting for spotify..."));
    assert_eq!(r.view.info, "Waiting for spotify...");
    // Once it plays, it is waited for as any input is.
    r.view.apps = vec![spotify()];
    assert_eq!(r.waiting_for(), None);
    assert!(r.poll(None, Clock::default()).is_none());
    assert_eq!(r.view.info, "Waiting for input...");
}

#[test]
fn all_apps_is_never_waited_for() {
    let mut r = app_source();
    r.view.status = RecStatus::Waiting;
    assert_eq!(r.waiting_for(), None);
}
