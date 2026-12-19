use super::QuietFx;
use std::time::{Duration, Instant};

#[test]
fn silent_effects_are_named_and_again_each_minute_while_sound_goes_in() {
    let mut q = QuietFx::default();
    let t = Instant::now();
    assert_eq!(q.say(&[], t), None);
    let silent = |n: u64| [("Raum".to_string(), n), ("Phasis".into(), n), ("Raum".into(), n)];
    assert_eq!(q.say(&silent(10), t).as_deref(), Some("Phasis, Raum demo over: SETTINGS > NI ACCOUNT"));
    assert_eq!(q.say(&silent(20), t + Duration::from_secs(30)), None, "said a moment ago");
    assert!(q.say(&silent(30), t + Duration::from_secs(61)).is_some());
    assert_eq!(q.say(&silent(30), t + Duration::from_secs(200)), None, "nothing plays");
    assert_eq!(q.say(&[], t + Duration::from_secs(201)), None);
    assert!(q.say(&silent(10), t + Duration::from_secs(202)).is_some(), "silent anew");
}

#[test]
fn a_project_without_such_effects_says_nothing() {
    let mut app = crate::App::default();
    app.new_project();
    app.status.clear();
    app.quiet_fx_tick();
    assert_eq!(app.status, "");
}
