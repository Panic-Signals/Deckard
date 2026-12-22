//! Where on the Maschine+ things go: its USB stick, or its SD card.

use super::card::{Card, STICK};
use super::plan::FROM_DESKTOP;
use std::collections::BTreeSet;

/// The stick and the card, as a sync finds them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Places {
    /// Free and total bytes on the stick; none: everything goes to the card.
    pub stick: Option<(u64, u64)>,
    /// The folders in each one's `Native Instruments`.
    pub on_stick: Vec<String>,
    pub on_card: Vec<String>,
    /// The samples sent before to each (under `DECKARD/From Desktop`): with a stick only.
    pub samples_on_stick: BTreeSet<String>,
    pub samples_on_card: BTreeSet<String>,
}

impl Places {
    pub(crate) fn look(card: &dyn Card) -> Result<Places, String> {
        let stick = card.stick()?;
        let on_stick = if stick.is_some() { card.folders(&format!("{STICK}/Native Instruments"))? } else { Vec::new() };
        let samples = |dir: &str| -> Result<BTreeSet<String>, String> {
            if stick.is_none() { Ok(BTreeSet::new()) } else { Ok(card.list(dir)?.into_keys().collect()) }
        };
        Ok(Places {
            on_stick,
            on_card: card.folders("Native Instruments")?,
            samples_on_stick: samples(&format!("{STICK}/{FROM_DESKTOP}"))?,
            samples_on_card: samples(FROM_DESKTOP)?,
            stick,
        })
    }

    /// Every library folder there is, on either.
    pub(crate) fn there(&self) -> Vec<String> {
        self.on_stick.iter().chain(&self.on_card).cloned().collect()
    }

    /// Whether `path` (`Native Instruments/<folder>/…`, of a library, the pictures or a
    /// plug-in: what can be sent again) goes to the stick: where its folder is, else to
    /// the stick unless the card is chosen.
    pub(crate) fn to_stick(&self, path: &str, to_card: bool) -> bool {
        let folder = path.split('/').nth(1).unwrap_or("");
        let has = |l: &[String]| l.iter().any(|n| n == folder);
        self.stick.is_some() && (has(&self.on_stick) || !(to_card || has(&self.on_card)))
    }

    /// A sample's `path` there: under `DECKARD/From Desktop` by the same rule, each file
    /// for itself; in a user folder, on the card.
    pub(crate) fn sample(&self, path: String, to_card: bool) -> String {
        let on_stick = format!("{STICK}/{path}");
        let stick = self.stick.is_some()
            && path.starts_with(FROM_DESKTOP)
            && (self.samples_on_stick.contains(&on_stick) || !(to_card || self.samples_on_card.contains(&path)));
        if stick { on_stick } else { path }
    }

    /// `path` there.
    pub(crate) fn path(&self, path: &str, to_card: bool) -> String {
        if self.to_stick(path, to_card) { format!("{STICK}/{path}") } else { path.to_string() }
    }
}
