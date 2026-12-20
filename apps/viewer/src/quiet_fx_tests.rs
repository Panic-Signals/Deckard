use super::QuietFx;
use std::time::{Duration, Instant};

#[test]
fn silent_effects_are_named_and_again_each_minute_while_sound_goes_in() {
    let mut q = QuietFx::default();
    let t = Instant::now();
    assert_eq!(q.say(&[], false, t), None);
    let silent = |n: u64| [("Raum".to_string(), n), ("Phasis".into(), n), ("Raum".into(), n)];
    assert_eq!(q.say(&silent(10), false, t).as_deref(), Some("Phasis, Raum demo over: SETTINGS > NI ACCOUNT"));
    assert_eq!(q.say(&silent(20), false, t + Duration::from_secs(30)), None, "said a moment ago");
    assert!(q.say(&silent(30), false, t + Duration::from_secs(61)).is_some());
    assert_eq!(q.say(&silent(30), false, t + Duration::from_secs(200)), None, "nothing plays");
    assert_eq!(q.say(&[], false, t + Duration::from_secs(201)), None);
    assert!(q.say(&silent(10), false, t + Duration::from_secs(202)).is_some(), "silent anew");
}

#[test]
fn activated_since_they_loaded_they_want_a_restart() {
    let silent = [("Raum".to_string(), 10)];
    let says = QuietFx::default().say(&silent, true, Instant::now());
    assert_eq!(says.as_deref(), Some("Raum demo over: SETTINGS > NI ACCOUNT > RESTART"));
}

#[test]
fn a_project_without_such_effects_says_nothing() {
    let mut app = crate::App::default();
    app.new_project();
    app.status.clear();
    app.quiet_fx_tick();
    assert_eq!(app.status, "");
}
