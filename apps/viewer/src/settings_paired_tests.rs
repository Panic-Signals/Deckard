//! The desktops paired with a Maschine+ for sync are kept in its settings, so pairing
//! survives a restart.

use crate::settings::Settings;
use crate::sync_server::Paired;

#[test]
fn paired_desktops_are_kept() {
    let mut s = Settings::parse("");
    assert!(s.paired_desktops.is_empty());
    s.paired_desktops =
        vec![Paired { name: "Studio Mac".into(), token: "ab12".into() }, Paired { name: "Laptop = old".into(), token: "cd34".into() }];
    let again = Settings::parse(&s.to_text());
    assert_eq!(again.paired_desktops, s.paired_desktops);
}
