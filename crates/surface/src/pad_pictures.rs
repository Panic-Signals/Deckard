//! The pads' pictures on Pad mode's page: in each pad's tile, its sample with where it's
//! playing, or the signal its sound has just made, and whether it's an instrument or an
//! effect. The app fills [`crate::View::pad_pictures`] while the page shows; a script
//! reads one with `deckard.pad_picture(n)`.

use crate::Shared;
use mlua::{Lua, Table};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// What a pad's sound is, for its picture.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PadKind {
    /// Something else that makes sound (an Audio plug-in's loop, say): its signal, no icon.
    #[default]
    Other,
    /// A sample: its waveform, and where it's playing.
    Sample,
    /// An instrument (a synth, a plug-in): its signal, under a keyboard.
    Instrument,
    /// An effect first in its chain: its signal, under "FX".
    Effect,
}

impl PadKind {
    /// Its name for the scripts.
    pub fn name(self) -> &'static str {
        match self {
            PadKind::Other => "other",
            PadKind::Sample => "sample",
            PadKind::Instrument => "instrument",
            PadKind::Effect => "effect",
        }
    }
}

/// One pad's picture.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PadPicture {
    pub kind: PadKind,
    /// Columns of (low, high), -1 to 1: a sample's whole length, or the signal, the
    /// newest at the right.
    pub wave: Arc<Vec<(f32, f32)>>,
    /// Where a sample is playing, 0 (its start) to 1.
    pub head: Option<f32>,
}

/// `deckard.pad_picture(n)`: pad `n`'s picture (1–16) as `{ kind, wave, head }`, or nil
/// when the page shows none or the pad has nothing to show.
pub(crate) fn install(lua: &Lua, d: &Table, shared: &Rc<RefCell<Shared>>) -> mlua::Result<()> {
    let sh = shared.clone();
    d.set(
        "pad_picture",
        lua.create_function(move |lua, n: usize| {
            let v = &sh.borrow().view;
            let Some(p) = n.checked_sub(1).and_then(|i| v.pad_pictures.get(i)).filter(|p| !p.wave.is_empty()) else {
                return Ok(None);
            };
            let t = lua.create_table()?;
            t.set("kind", p.kind.name())?;
            t.set("wave", lua.create_sequence_from(p.wave.iter().flat_map(|&(lo, hi)| [lo, hi]))?)?;
            t.set("head", p.head)?;
            Ok(Some(t))
        })?,
    )
}
