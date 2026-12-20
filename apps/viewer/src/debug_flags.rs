//! Feature flags: work in progress a build carries switched off, for whoever wants to
//! try it (Preferences ▸ Debug, shown in debug mode).
//!
//! A flag is declared here, in [`FLAGS`], and asked for with [`on`]. Which are on is kept
//! in `settings.txt` (`flag.<name> = true`); a name this build doesn't know is kept as it
//! is, so going back to an older build doesn't forget what a newer one had on.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::RwLock;

/// One flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flag {
    /// What code asks for and the settings file says: lowercase, `-` between words.
    pub name: &'static str,
    /// What the list calls it.
    pub title: &'static str,
    /// What turning it on does, in a sentence.
    pub about: &'static str,
    /// Whether it is read once, at start: a change takes a restart.
    pub restart: bool,
}

/// Every flag of this build. (None yet: add one here, and ask for it with [`on`].)
pub const FLAGS: &[Flag] = &[];

/// The flags that are on now, and the ones that were when the app started.
#[derive(Default)]
struct State {
    now: BTreeSet<String>,
    at_start: Option<BTreeSet<String>>,
}

static STATE: RwLock<State> = RwLock::new(State { now: BTreeSet::new(), at_start: None });

fn names(flags: &BTreeMap<String, bool>) -> BTreeSet<String> {
    flags.iter().filter(|(_, on)| **on).map(|(n, _)| n.clone()).collect()
}

/// Take up the settings' flags: the first time, they are also what was on at start.
pub fn apply(flags: &BTreeMap<String, bool>) {
    let mut s = STATE.write().unwrap_or_else(|e| e.into_inner());
    s.now = names(flags);
    if s.at_start.is_none() {
        s.at_start = Some(s.now.clone());
    }
}

/// Whether flag `name` is on.
pub fn on(name: &str) -> bool {
    STATE.read().unwrap_or_else(|e| e.into_inner()).now.contains(name)
}

/// Whether flag `name` was on when the app started: what a flag that takes a restart
/// goes by.
pub fn on_at_start(name: &str) -> bool {
    STATE.read().unwrap_or_else(|e| e.into_inner()).at_start.as_ref().is_some_and(|s| s.contains(name))
}

/// Whether `flag` is waiting for a restart: it takes one, and isn't as it was at start.
pub fn restart_pending(flag: &Flag) -> bool {
    flag.restart && on(flag.name) != on_at_start(flag.name)
}

/// The flags that are on, for the log: `none`, or their names.
pub fn summary(flags: &BTreeMap<String, bool>) -> String {
    let on = names(flags);
    if on.is_empty() { "none".into() } else { on.into_iter().collect::<Vec<_>>().join(", ") }
}

/// `flag.<name>` lines for the settings file, in name order.
pub fn to_text(flags: &BTreeMap<String, bool>) -> String {
    flags.iter().map(|(n, on)| format!("flag.{n} = {on}\n")).collect()
}

/// Take a settings line's `key` and value when it is a flag's.
pub fn parse(flags: &mut BTreeMap<String, bool>, key: &str, value: &str) -> bool {
    let Some(name) = key.strip_prefix("flag.").filter(|n| !n.is_empty()) else { return false };
    flags.insert(name.to_string(), value == "true");
    true
}
