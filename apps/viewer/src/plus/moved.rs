//! A Maschine+ paired before, found at a new address (routers give out addresses again): it
//! knows this computer's pairing there, so it's that one, kept at its new address.

use super::find::Found;
use super::store::Unit;
use super::{Answer, Target};
use crate::App;
use std::collections::HashSet;

/// The addresses found that no pairing is at, not yet asked about, each with the pairings
/// it could be (those whose Maschine+ isn't found where it was).
pub(crate) fn to_ask(found: &[Found], units: &[Unit], asked: &HashSet<String>) -> Vec<(String, Vec<Unit>)> {
    let lost: Vec<Unit> = units.iter().filter(|u| !found.iter().any(|f| f.address == u.address)).cloned().collect();
    if lost.is_empty() {
        return Vec::new();
    }
    found
        .iter()
        .filter(|f| !units.iter().any(|u| u.address == f.address) && !asked.contains(&f.address))
        .map(|f| (f.address.clone(), lost.clone()))
        .collect()
}

/// Whether the Maschine+ at `address` knows the pairing `token`.
pub(crate) fn knows(address: &str, token: &str) -> bool {
    super::card::hello(address, Some(token)).is_ok_and(|v| v["paired"] == true)
}

impl App {
    /// Ask each Maschine+ found at an address no pairing is at whether it's one paired before.
    pub(super) fn plus_recognise(&mut self, found: &[Found]) {
        let units = self.plus.store().units.clone();
        for (address, could_be) in to_ask(found, &units, &self.plus.asked) {
            self.plus.asked.insert(address.clone());
            self.plus.ask(move || {
                match could_be.into_iter().find(|u| knows(&address, &u.token)) {
                    Some(u) => Answer::Moved(u.address, address),
                    // (Not one paired before: offered to pair with.)
                    None => Answer::Failed(String::new()),
                }
            });
        }
    }

    /// The Maschine+ paired at `from` is at `to` now.
    pub(super) fn plus_moved(&mut self, from: &str, to: &str) {
        let s = self.plus.store();
        s.units.retain(|u| u.address != to);
        let Some(u) = s.units.iter_mut().find(|u| u.address == from) else { return };
        u.address = to.to_string();
        let moved = u.clone();
        self.plus.save();
        if matches!(&self.plus.target, Some(Target::Wifi(t)) if t.address == from) {
            self.plus.target = Some(Target::Wifi(moved.clone()));
            self.plus.look = None;
            self.plus_look();
        }
        self.plus.message = format!("{} is at {to} now", moved.name);
    }
}
