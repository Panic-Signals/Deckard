//! How often [`Surface::outputs`](crate::Surface::outputs) draws the MK3's screens. The
//! scripts drew them on every app frame (~75 a second while playing) and the picture was
//! compared after: the screens took about 38 a second, so half the drawing (~19 ms/s on
//! the Pad Mode page, trace 2026-12-08) was thrown away. With a gap set, the screens are
//! drawn at most once a gap, except at once after the controller's own input, so a
//! press or a turn shows as fast as before. A draw put off is owed: the app wakes for it.

use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct ScreenPace {
    /// The shortest time between two pictures; zero draws on every call (the default).
    pub(crate) gap: Duration,
    drawn: Option<Instant>,
    /// The controller's input since the last picture.
    pub(crate) input: bool,
    /// A draw was put off since the last picture.
    owed: bool,
}

impl ScreenPace {
    /// Whether to draw at `now` (`forced`: something the picture shows changed, such as a
    /// new plug-in picture); a draw is counted as made.
    pub(crate) fn due(&mut self, now: Instant, forced: bool) -> bool {
        let due = self.gap.is_zero() || self.input || forced || self.drawn.is_none_or(|t| now.saturating_duration_since(t) >= self.gap);
        if due {
            self.drawn = Some(now);
            self.input = false;
        }
        self.owed = !due;
        due
    }

    /// How long until a draw put off is due, if one was.
    pub(crate) fn owed(&self, now: Instant) -> Option<Duration> {
        let at = self.drawn?;
        self.owed.then(|| self.gap.saturating_sub(now.saturating_duration_since(at)))
    }
}
