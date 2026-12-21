//! Sampling ▸ RECORD's App source: recording another application's audio.

use crate::layout::sampling::{RecParam, RecStatus};
use crate::recorder::{AppErrorFn, Clock, Finished, Recorder, SOURCE_APP, SOURCES, StartWith, THRESHOLD_OFF};
use crate::recorder_app::app_choices;
use deckard_app_capture::{AppId, AppInfo, Format, Target};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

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
    AppInfo { id: AppId("spotify".into()), name: "Spotify".into(), live: true }
}

fn quiet(app: AppInfo) -> AppInfo {
    AppInfo { live: false, ..app }
}

fn app_source() -> Recorder {
    let mut r = Recorder::new();
    r.view.set(RecParam::Source, SOURCE_APP as i64);
    r
}

fn ok_44k(_: &Target, _: AppErrorFn) -> Result<Format, String> {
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
    assert_eq!(app_choices(&r.view), (vec!["All apps".to_string(), "Spotify".to_string()], 0, vec![-1, 0]));
    r.view.set(RecParam::App, 0);
    assert_eq!(r.view.app, Some(AppId("spotify".into())));
    assert_eq!(app_choices(&r.view).1, 1);
    r.view.set(RecParam::App, -1);
    assert_eq!(r.view.app, None);
}

#[test]
fn a_chosen_app_that_left_the_list_stays_choosable() {
    let mut r = app_source();
    r.view.app = Some(AppId("spotify".into()));
    r.view.apps = vec![];
    let (labels, at, values) = app_choices(&r.view);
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

fn failing(_: &Target, _: AppErrorFn) -> Result<Format, String> {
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

fn recording_targets(t: &Target, _: AppErrorFn) -> Result<Format, String> {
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
    // Listed (seen this session, or open), but not playing: named as the list names it.
    r.view.apps = vec![quiet(spotify())];
    r.view.set(RecParam::Mode, 0);
    r.view.threshold = -12.0;
    r.start(with());
    assert_eq!(r.view.status, RecStatus::Waiting);
    assert_eq!(r.waiting_for().as_deref(), Some("Waiting for Spotify..."));
    assert_eq!(r.view.info, "Waiting for Spotify...");
    // Not listed at all: its id.
    r.view.apps = vec![];
    assert_eq!(r.waiting_for().as_deref(), Some("Waiting for spotify..."));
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

fn knobs(r: &Recorder) -> deckard_lua_host::state::KnobPage {
    let k =
        crate::record_knobs::knobs(&r.view, &crate::settings::Settings::default(), &deckard_model::Project::default(), (0, 0), true, None);
    k.pages.into_iter().find(|p| p.name == "INPUT").expect("the INPUT page")
}

#[test]
fn app_source_shows_an_app_knob_and_no_monitor() {
    let mut r = app_source();
    r.view.apps = vec![spotify()];
    let page = knobs(&r);
    let names: Vec<(&str, &str)> = page.knobs.iter().map(|k| (k.name.as_str(), k.text.as_str())).collect();
    assert_eq!(names, vec![("SOURCE", "App"), ("APP", "All apps")]);
    // An interface's input still has MONITOR.
    r.view.set(RecParam::Source, 0);
    assert!(knobs(&r).knobs.iter().any(|k| k.name == "MONITOR"));
}

#[test]
fn turning_app_picks_the_next_app() {
    let mut r = app_source();
    r.view.apps = vec![spotify()];
    let k =
        crate::record_knobs::knobs(&r.view, &crate::settings::Settings::default(), &deckard_model::Project::default(), (0, 0), true, None);
    let crate::record_knobs::Apply::Param(p, Some(values)) = k.apply["App"].clone() else { panic!("a choice") };
    assert_eq!(p, RecParam::App);
    // One step on from All apps.
    r.view.set(p, values[1]);
    assert_eq!(r.view.app, Some(AppId("spotify".into())));
}

static ASKED: AtomicUsize = AtomicUsize::new(0);

fn counting(_: &Target, _: AppErrorFn) -> Result<Format, String> {
    ASKED.fetch_add(1, SeqCst);
    Ok(Format { rate: 44_100, channels: 2 })
}

#[test]
fn the_hidden_monitor_and_the_interface_do_not_reopen_the_capture() {
    let mut r = app_source();
    r.with_app_opener(counting);
    r.meter(true, with());
    assert_eq!(ASKED.load(SeqCst), 1);
    r.view.monitor = true;
    let mut other = with();
    other.device = Some("Another interface".into());
    r.meter(true, other);
    assert_eq!(ASKED.load(SeqCst), 1);
}

static RELEASED: AtomicUsize = AtomicUsize::new(0);

fn counting_again(_: &Target, _: AppErrorFn) -> Result<Format, String> {
    RELEASED.fetch_add(1, SeqCst);
    Ok(Format { rate: 44_100, channels: 2 })
}

#[test]
fn releasing_the_interface_leaves_an_app_capture_alone() {
    let mut r = app_source();
    r.with_app_opener(counting_again);
    r.meter(true, with());
    r.release_input();
    r.meter(true, with());
    assert_eq!(RELEASED.load(SeqCst), 1, "still open, not reopened");
}

static LISTING_FAILS: AtomicBool = AtomicBool::new(false);
static LISTED: AtomicUsize = AtomicUsize::new(0);

fn listing() -> Result<Vec<AppInfo>, String> {
    LISTED.fetch_add(1, SeqCst);
    if LISTING_FAILS.load(SeqCst) { Err("no list".into()) } else { Ok(vec![spotify()]) }
}

#[test]
fn a_failing_lookup_keeps_another_error_and_clears_only_its_own() {
    let mut r = app_source();
    r.with_app_lister(listing);
    // A failing lookup doesn't replace another cause's error.
    LISTING_FAILS.store(true, SeqCst);
    r.view.error = Some("other".into());
    r.refresh_apps();
    assert_eq!(r.view.error.as_deref(), Some("other"));
    // With none, it reports, and clears its own once the lookup works again.
    r.view.error = None;
    r.apps_at = None;
    r.refresh_apps();
    assert_eq!(r.view.error.as_deref(), Some("no list"));
    LISTING_FAILS.store(false, SeqCst);
    r.apps_at = None;
    r.refresh_apps();
    assert_eq!(r.view.error, None);
    assert_eq!(r.view.apps, vec![spotify()]);
    // Another cause's error survives a good lookup.
    r.view.error = Some("other".into());
    r.apps_at = None;
    r.refresh_apps();
    assert_eq!(r.view.error.as_deref(), Some("other"));
    // Even when the lookup's own error came first and another replaced it since.
    LISTING_FAILS.store(true, SeqCst);
    r.view.error = None;
    r.apps_at = None;
    r.refresh_apps();
    assert_eq!(r.view.error.as_deref(), Some("no list"));
    r.view.error = Some("other".into());
    LISTING_FAILS.store(false, SeqCst);
    r.apps_at = None;
    r.refresh_apps();
    assert_eq!(r.view.error.as_deref(), Some("other"));
}

fn quiet_spotify() -> Result<Vec<AppInfo>, String> {
    LISTED.fetch_add(1, SeqCst);
    Ok(vec![quiet(spotify())])
}

#[test]
fn polling_looks_up_the_apps_only_while_waiting_for_a_quiet_app() {
    let mut r = app_source();
    r.with_app_lister(quiet_spotify);
    r.with_app_opener(ok_44k);
    // Metering only: polling doesn't list (the meter does, while the tab shows).
    let before = LISTED.load(SeqCst);
    r.poll(None, Clock::default());
    assert_eq!(LISTED.load(SeqCst), before);
    // Armed for an app that isn't playing: it looks, until the app plays.
    r.view.app = Some(AppId("spotify".into()));
    r.view.set(RecParam::Mode, 0);
    r.view.threshold = -12.0;
    r.start(with());
    assert_eq!(r.view.status, RecStatus::Waiting);
    r.poll(None, Clock::default());
    assert!(LISTED.load(SeqCst) > before);
    assert_eq!(r.view.apps, vec![quiet(spotify())]);
    assert_eq!(r.view.info, "Waiting for Spotify...");
    r.with_app_lister(listing);
    r.apps_at = None;
    r.poll(None, Clock::default());
    assert_eq!(r.view.apps, vec![spotify()]);
    assert_eq!(r.waiting_for(), None, "it began to play while waited for");
    let after = LISTED.load(SeqCst);
    r.apps_at = None;
    r.poll(None, Clock::default());
    assert_eq!(LISTED.load(SeqCst), after, "playing: no more lookups");
}

static ERROR_FN: Mutex<Option<AppErrorFn>> = Mutex::new(None);

fn keeps_its_error_fn(_: &Target, error: AppErrorFn) -> Result<Format, String> {
    *ERROR_FN.lock().unwrap() = Some(error);
    Ok(Format { rate: 48_000, channels: 2 })
}

#[test]
fn an_error_after_the_capture_opened_reaches_the_view() {
    let mut r = app_source();
    r.with_app_opener(keeps_its_error_fn);
    r.meter(true, with());
    assert_eq!(r.view.error, None);
    // From the capture's own thread, later.
    let mut tell = ERROR_FN.lock().unwrap().take().expect("the error callback");
    std::thread::spawn(move || tell("DECKARD isn't allowed to record".into())).join().unwrap();
    r.poll(None, Clock::default());
    assert_eq!(r.view.error.as_deref(), Some("DECKARD isn't allowed to record"));
}

static GROWING: AtomicBool = AtomicBool::new(false);

fn growing() -> Result<Vec<AppInfo>, String> {
    let audacity = AppInfo { id: AppId("audacity".into()), name: "Audacity".into(), live: true };
    if GROWING.load(SeqCst) { Ok(vec![audacity, spotify()]) } else { Ok(vec![spotify()]) }
}

#[test]
fn a_choice_drawn_before_the_list_grew_still_picks_its_app() {
    let mut r = app_source();
    r.with_app_lister(growing);
    r.refresh_apps();
    let (labels, _, values) = app_choices(&r.view);
    assert_eq!(labels[1], "Spotify");
    // An app sorting first appears between drawing the field and turning it.
    GROWING.store(true, SeqCst);
    r.apps_at = None;
    r.refresh_apps();
    assert_eq!(r.view.apps.len(), 2);
    r.view.set(RecParam::App, values[1]);
    assert_eq!(r.view.app, Some(AppId("spotify".into())));
}
