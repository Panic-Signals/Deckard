//! Which applications to offer: every one seen this session, except DECKARD, and which
//! of them play now.

use crate::{AppId, AppInfo};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

struct Seen {
    name: String,
    last_seen: Instant,
}

pub struct AppBook {
    own_pid: u32,
    seen: HashMap<AppId, Seen>,
    /// Ids that had a process of ours among them.
    own: HashSet<AppId>,
    live: HashSet<AppId>,
}

impl AppBook {
    pub fn new(own_pid: u32) -> Self {
        AppBook { own_pid, seen: HashMap::new(), own: HashSet::new(), live: HashSet::new() }
    }

    /// The apps with an audio stream right now, as (pid, id, name).
    pub fn saw(&mut self, live: &[(u32, AppId, String)], now: Instant) {
        self.live.clear();
        for (pid, id, name) in live {
            if *pid == self.own_pid {
                self.own.insert(id.clone());
            }
            self.live.insert(id.clone());
            self.seen.insert(id.clone(), Seen { name: name.clone(), last_seen: now });
        }
    }

    /// Apps there are but that aren't playing, as (pid, id, name); after `saw`, whose
    /// live ones they leave alone.
    #[allow(dead_code)] // for the macOS backend
    pub fn saw_idle(&mut self, present: &[(u32, AppId, String)], now: Instant) {
        for (pid, id, name) in present {
            if *pid == self.own_pid {
                self.own.insert(id.clone());
            }
            self.seen.insert(id.clone(), Seen { name: name.clone(), last_seen: now });
        }
    }

    /// Everything seen this session (no expiry), by name ignoring case, then by id.
    pub fn list(&self, _now: Instant) -> Vec<AppInfo> {
        let mut out: Vec<(&AppId, &Seen)> = self.seen.iter().filter(|(id, _)| !self.own.contains(*id)).collect();
        out.sort_by(|a, b| {
            a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()).then(a.1.last_seen.cmp(&b.1.last_seen)).then(a.0.0.cmp(&b.0.0))
        });
        out.into_iter().map(|(id, s)| AppInfo { id: id.clone(), name: s.name.clone(), live: self.live.contains(id) }).collect()
    }

    /// Does this app have a stream right now?
    #[allow(dead_code)] // for the Windows and Linux backends, and the tests
    pub fn is_live(&self, id: &AppId) -> bool {
        self.live.contains(id)
    }
}
