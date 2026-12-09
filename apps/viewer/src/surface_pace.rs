//! DECKARD's own controller layer, frame by frame: one copy of the frame's view that
//! the MK3's scripts and the JAM's take as it is (each compared and copied the whole
//! view for itself, ~4 ms/s while playing, trace 2026-12-08), and how often the MK3's
//! screens are drawn.

use std::rc::Rc;
use std::time::Duration;

use crate::App;

/// The shortest time between two MK3 screen pictures, outside the controller's own
/// input (which shows at once). The scripts drew the screens on every frame, ~75 a
/// second while playing, and the screens took ~38 of them.
pub(crate) const SCREEN_GAP: Duration = Duration::from_millis(20);

impl App {
    /// This frame's view for the controller layer: the MK3's scripts hold this copy, and
    /// the JAM's take it from `frame_surface_view`.
    pub(crate) fn shared_surface_view(&mut self) -> Rc<deckard_surface::View> {
        let v = Rc::new(self.surface_view());
        self.surface.share_view(&v);
        v
    }

    /// When to wake for the MK3: at `after` (its own pace), or sooner for a screen
    /// picture the surface put off.
    pub(crate) fn wake_for_screens(&self, after: Option<Duration>) -> Option<Duration> {
        after.map(|a| self.surface.screen_owed().map_or(a, |owed| a.min(owed)))
    }
}
