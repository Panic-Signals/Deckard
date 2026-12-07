use crate::macos::is_supported;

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
