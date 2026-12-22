//! The Maschine+ says so when a Native Instruments effect has gone silent: started from
//! the stick they run as demos until they're activated for it (src/ni_access.rs). A demo
//! ends after 30 minutes and silences all that goes through it until DECKARD starts again.

use std::time::{Duration, Instant};

/// How long until it's said again, while sound still goes in.
const AGAIN: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(crate) struct QuietFx {
    said: Option<Instant>,
    /// The silent frames counted when it was last looked at.
    seen: u64,
}

impl QuietFx {
    /// What to say at `now` about the `silent` effects (each one's name, and the frames
    /// of sound it has swallowed), if anything: not while nothing plays. `activated` since
    /// they were loaded: they only need DECKARD to start again.
    pub(crate) fn say(&mut self, silent: &[(String, u64)], activated: bool, now: Instant) -> Option<String> {
        let frames = silent.iter().map(|(_, n)| n).sum();
        let playing = frames > std::mem::replace(&mut self.seen, frames);
        if silent.is_empty() {
            self.said = None;
        }
        if !playing || self.said.is_some_and(|t| now.saturating_duration_since(t) < AGAIN) {
            return None;
        }
        self.said = Some(now);
        let mut names: Vec<&str> = silent.iter().map(|(n, _)| n.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        let restart = if activated { " > RESTART" } else { "" };
        Some(format!("{} demo over: SETTINGS > NI ACCOUNT{restart}", names.join(", ")))
    }
}

impl crate::App {
    pub(crate) fn quiet_fx_tick(&mut self) {
        let silent: Vec<(String, u64)> = self
            .samples
            .plugins
            .instances()
            .filter(|(_, p)| p.vendor() == "Native Instruments")
            .filter_map(|(_, p)| Some((p.name().to_string(), p.quiet().silent_for(p.sample_rate())?)))
            .collect();
        let now = Instant::now();
        if let Some(text) = self.notice.quiet.say(&silent, self.wifi.ni.wants_restart(), now) {
            self.status = text.clone();
            self.notice.show(text, now);
        }
    }
}

#[cfg(test)]
#[path = "quiet_fx_tests.rs"]
mod tests;
