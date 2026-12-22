//! The Linux plug-ins on this computer, looked for again while the Plug-ins step is open:
//! one just put in the folder shows up by itself.

use super::desk;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(crate) struct Watch {
    looking: Option<Receiver<Vec<PathBuf>>>,
    looked: Option<Instant>,
}

impl crate::App {
    /// Take what was found, and look again when it's time.
    pub(super) fn plus_watch_plugins(&mut self, ctx: &eframe::egui::Context) {
        ctx.request_repaint_after(Duration::from_millis(500));
        match self.plus.plugins.looking.as_ref().map(Receiver::try_recv) {
            Some(Err(TryRecvError::Empty)) => return,
            Some(Ok(found)) => {
                if let Some(look) = &mut self.plus.look {
                    look.plugins = found;
                }
            }
            _ => {}
        }
        self.plus.plugins.looking = None;
        if self.plus.plugins.looked.is_some_and(|t| t.elapsed() < EVERY) {
            return;
        }
        self.plus.plugins.looked = Some(Instant::now());
        let dirs = self.plus_plugin_folders();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(desk::linux_plugins(&dirs));
        });
        self.plus.plugins.looking = Some(rx);
    }
}
