//! A message the controller's info bar shows for a few seconds, for what the desktop's
//! status line says that the controller should too (a project's plug-ins that aren't
//! available, on a Maschine+ with no other screen to say it).

use std::time::{Duration, Instant};

/// How long a notice shows.
const SHOWN: Duration = Duration::from_secs(8);

#[derive(Default)]
pub(crate) struct Notice {
    shown: Option<(String, Instant)>,
    pub(crate) quiet: crate::quiet_fx::QuietFx,
}

impl Notice {
    pub(crate) fn show(&mut self, text: String, now: Instant) {
        self.shown = Some((text, now));
    }

    /// The notice showing at `now`, if one is.
    pub(crate) fn at(&self, now: Instant) -> Option<&str> {
        self.shown.as_ref().filter(|(_, from)| now.saturating_duration_since(*from) < SHOWN).map(|(t, _)| t.as_str())
    }
}

/// "Not available: …" naming each plug-in in `errors` ("<name>: <why>") once.
pub(crate) fn unavailable(errors: &[String]) -> Option<String> {
    let mut names: Vec<&str> = Vec::new();
    for e in errors {
        let name = e.split_once(':').map_or(e.as_str(), |(n, _)| n).trim();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    (!names.is_empty()).then(|| format!("Not available: {}", names.join(", ")))
}
