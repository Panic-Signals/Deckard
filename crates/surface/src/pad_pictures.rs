//! The pads' pictures on Pad mode's page: in each pad's tile, its sample with where it's
//! playing, or the signal its sound has just made, and whether it's an instrument or an
//! effect. The app fills [`crate::View::pad_pictures`] while the page shows; a script
//! reads one with `deckard.pad_picture(n)`, and draws its wave with `screen:wave`, in
//! Rust: drawn column by column in Lua, sixteen waves a frame were a third of the UI
//! thread's time while the song played (trace 2026-12-07).

use crate::Shared;
use crate::screen::{Paint, Picture};
use mlua::{Lua, MetaMethod, Table, UserData, UserDataMethods, Value};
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
            t.set("wave", PadWave(p.wave.clone()))?;
            t.set("head", p.head)?;
            Ok(Some(t))
        })?,
    )
}

/// A pad's wave as the scripts get it: a handle rather than a table, so it isn't copied
/// into Lua every frame. `#wave` and `wave[i]` still read it as `min, max, min, max …`.
#[derive(Clone)]
pub struct PadWave(pub Arc<Vec<(f32, f32)>>);

impl UserData for PadWave {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_meta_method(MetaMethod::Len, |_, w, ()| Ok(w.0.len() * 2));
        m.add_meta_method(MetaMethod::Index, |_, w, i: Value| {
            let i = match i {
                Value::Integer(i) => i,
                Value::Number(n) if n.fract() == 0.0 => n as i64,
                _ => return Ok(None),
            };
            let Some(at) = i.checked_sub(1).and_then(|i| usize::try_from(i).ok()) else { return Ok(None) };
            Ok(w.0.get(at / 2).map(|&(lo, hi)| if at % 2 == 0 { lo } else { hi }))
        });
    }
}

/// `screen:wave(x, y, w, h, wave, color, sample, head)`: a pad picture's wave in its box.
#[derive(Clone, PartialEq)]
pub struct WaveOp {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub columns: Arc<Vec<(f32, f32)>>,
    pub ink: Paint,
    /// A sample's: faint, and bright up to `head`. Otherwise a signal: bright, on a faint
    /// middle line.
    pub sample: bool,
    /// Where a sample is playing, 0–1.
    pub head: Option<f32>,
}

/// The columns `screen:wave` draws: a pad picture's `wave`, or a script's own
/// `{ min, max, min, max … }`.
pub(crate) fn columns(v: &Value) -> mlua::Result<Arc<Vec<(f32, f32)>>> {
    match v {
        Value::UserData(u) => Ok(u.borrow::<PadWave>()?.0.clone()),
        Value::Table(t) => {
            let flat = t.sequence_values::<f32>().collect::<mlua::Result<Vec<f32>>>()?;
            Ok(Arc::new(flat.chunks_exact(2).map(|c| (c[0], c[1])).collect()))
        }
        _ => Err(mlua::Error::runtime("a wave: a pad picture's `wave`, or { min, max, … }")),
    }
}

/// `ink` at `alpha` (0–255), as a script's `{ r, g, b, alpha }`.
fn faint(ink: Paint, alpha: f64) -> Paint {
    Paint { rgb: ink.rgb, alpha: (alpha / 255.0).clamp(0.0, 1.0) as f32 }
}

impl Picture {
    /// [`WaveOp`], pixel for pixel as `lib/pad_picture.lua` drew it with `screen:rect`
    /// (its arithmetic in Lua's doubles), one column at a time.
    pub(crate) fn wave(&mut self, op: &WaveOp) {
        let WaveOp { x, y, w, h, ref columns, ink, sample, head } = *op;
        let n = columns.len() as i64;
        if n == 0 || w < 4 {
            return;
        }
        let (mid, half) = (f64::from(y) + f64::from(h) / 2.0, f64::from(h) / 2.0);
        let head = head.filter(|_| sample).map(|t| ((f64::from(t) * f64::from(w)).floor() as i64).clamp(0, i64::from(w) - 1) as i32);
        if !sample {
            self.fill(x, mid.floor() as i32, w, 1, faint(ink, 60.0), 1.0);
        }
        let dim = faint(ink, 105.0);
        for c in 0..w {
            let (lo, hi) = columns[(i64::from(c) * n / i64::from(w)).min(n - 1) as usize];
            let (lo, hi) = (f64::from(lo), f64::from(hi));
            if hi - lo > 0.01 {
                let top = (mid - hi.min(1.0) * half).floor() as i32;
                let bottom = (mid - lo.max(-1.0) * half).ceil() as i32;
                let lit = !sample || head.is_some_and(|at| c <= at);
                self.fill(x + c, top, 1, (bottom - top).max(1), if lit { ink } else { dim }, 1.0);
            }
        }
        if let Some(at) = head {
            self.fill(x + at, y, 1, h, ink, 1.0);
        }
    }
}
