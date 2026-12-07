use crate::macos::{NO_SIGNAL, is_supported, looks_refused};
use std::time::{Duration, Instant};

#[test]
fn the_running_os_version_decides_availability() {
    assert!(is_supported(14, 2));
    assert!(is_supported(15, 0));
    assert!(is_supported(26, 3));
    assert!(!is_supported(14, 1));
    assert!(!is_supported(13, 9));
}

#[test]
fn listing_apps_does_not_fail() {
    // Needs no permission.
    assert!(crate::apps().is_ok());
}

#[test]
fn only_zeros_while_the_app_plays_looks_refused_after_three_seconds() {
    let t = Instant::now();
    let later = t + NO_SIGNAL;
    assert_eq!(NO_SIGNAL, Duration::from_secs(3));
    assert!(looks_refused(false, t, later, true));
    assert!(!looks_refused(false, t, t + Duration::from_secs(2), true), "too soon");
    assert!(!looks_refused(true, t, later, true), "something was heard");
    assert!(!looks_refused(false, t, later, false), "nothing plays: silence is right");
}
