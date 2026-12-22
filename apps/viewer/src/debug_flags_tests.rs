use crate::debug_flags::{self, Flag};
use crate::settings::Settings;
use std::collections::BTreeMap;

fn flags(on: &[(&str, bool)]) -> BTreeMap<String, bool> {
    on.iter().map(|(n, v)| (n.to_string(), *v)).collect()
}

#[test]
fn this_build_declares_well_formed_flags() {
    let mut seen = std::collections::BTreeSet::new();
    for f in debug_flags::FLAGS {
        assert!(!f.name.is_empty() && f.name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'), "{}", f.name);
        assert!(!f.title.is_empty() && !f.about.is_empty(), "{} says what it is", f.name);
        assert!(seen.insert(f.name), "{} is declared once", f.name);
    }
}

#[test]
fn settings_keep_flags_and_ones_they_dont_know() {
    let mut s = Settings::default();
    assert!(!s.debug_mode, "debug mode is off until asked for");
    assert!(s.flags.is_empty());
    s.debug_mode = true;
    s.debug_console = false;
    s.flags = flags(&[("new-thing", true), ("from-a-newer-build", true), ("off-again", false)]);
    let text = s.to_text();
    assert!(text.contains("debug_mode = true\n") && text.contains("debug_console = false\n"));
    assert!(text.contains("flag.new-thing = true\n") && text.contains("flag.off-again = false\n"));
    let back = Settings::parse(&text);
    assert!(back.debug_mode && !back.debug_console);
    assert_eq!(back.flags, s.flags, "a name this build doesn't declare survives");
    assert!(Settings::parse("").debug_console, "the console shows when debug mode is first turned on");
}

#[test]
fn only_flag_lines_are_taken_as_flags() {
    let mut f = BTreeMap::new();
    assert!(debug_flags::parse(&mut f, "flag.x", "true"));
    assert!(!debug_flags::parse(&mut f, "flag.", "true"));
    assert!(!debug_flags::parse(&mut f, "flagrant", "true"));
    assert!(!debug_flags::parse(&mut f, "theme", "true"));
    assert_eq!(f, flags(&[("x", true)]));
}

/// (The flags' state is the process's: these names are this test's own.)
#[test]
fn a_flag_is_on_when_the_settings_say_so_and_a_restart_flag_waits() {
    let live = Flag { name: "test-live-flag", title: "Live", about: "At once.", restart: false };
    let slow = Flag { name: "test-restart-flag", title: "Slow", about: "Next start.", restart: true };
    assert!(!debug_flags::on(live.name) && !debug_flags::on(slow.name));
    // (Whatever another test applied first, neither of these was on at start.)
    debug_flags::apply(&flags(&[]));
    debug_flags::apply(&flags(&[(live.name, true), (slow.name, true)]));
    assert!(debug_flags::on(live.name) && debug_flags::on(slow.name));
    assert!(!debug_flags::on_at_start(slow.name), "it wasn't on when the app started");
    assert!(debug_flags::restart_pending(&slow), "so it waits for a restart");
    assert!(!debug_flags::restart_pending(&live), "one that doesn't need a restart never waits");
    debug_flags::apply(&flags(&[(live.name, false), (slow.name, false)]));
    assert!(!debug_flags::on(live.name));
    assert!(!debug_flags::restart_pending(&slow), "back as it started");
}

#[test]
fn the_summary_names_what_is_on() {
    assert_eq!(debug_flags::summary(&flags(&[])), "none");
    assert_eq!(debug_flags::summary(&flags(&[("b", true), ("a", true), ("c", false)])), "a, b");
}
