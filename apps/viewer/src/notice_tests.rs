use std::time::{Duration, Instant};

use crate::notice::{Notice, unavailable};

#[test]
fn the_plugins_a_project_couldnt_load_are_named_once() {
    let errors = [
        "Lemondrop: plug-in not found".to_string(),
        "Hologram: the plug-in's ModuleEntry threw".into(),
        "Lemondrop: plug-in not found".into(),
    ];
    assert_eq!(unavailable(&errors).as_deref(), Some("Not available: Lemondrop, Hologram"));
    assert_eq!(unavailable(&[]), None);
}

#[test]
fn a_notice_shows_for_a_while() {
    let mut n = Notice::default();
    let t = Instant::now();
    assert_eq!(n.at(t), None);
    n.show("Not available: FM8".into(), t);
    assert_eq!(n.at(t + Duration::from_secs(5)), Some("Not available: FM8"));
    assert_eq!(n.at(t + Duration::from_secs(9)), None);
}
