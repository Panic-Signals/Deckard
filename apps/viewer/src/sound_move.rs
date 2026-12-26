//! Moving a sound one slot within its group (the controller's Pad mode, SHIFT + MOVE):
//! positional runtime state stays with the document's Sound identities, including
//! through undo (as `group_move` keeps a Group's).
use crate::App;

/// The sounds last seen in each group, to notice two that traded places.
#[derive(Default)]
pub(crate) struct State {
    generation: u64,
    revision: Option<u64>,
    ids: Vec<Vec<u64>>,
}

impl App {
    /// The controller's MOVE: sound `from` of group `g` to its neighbour's slot `to`.
    pub(crate) fn move_sound_from_controller(&mut self, g: usize, from: usize, to: usize) {
        if let Err(e) = self.move_sound(g, from, to) {
            self.status = format!("can't move the sound: {e}");
        }
    }

    /// Sound `from` of group `g` trades places with its neighbour `to` (one undo step);
    /// the focus goes with it.
    pub(crate) fn move_sound(&mut self, g: usize, from: usize, to: usize) -> Result<(), String> {
        let Some(doc) = self.doc.clone() else { return Ok(()) };
        let n = doc.borrow().project().groups.get(g).map_or(0, |x| x.sounds.len());
        if from >= n || to >= n || from.abs_diff(to) != 1 {
            return Ok(());
        }
        self.end_mod_take();
        self.follow_sound_moves();
        doc.borrow_mut().swap_sounds(g, from, to)?;
        self.follow_sound_moves();
        Ok(())
    }

    /// Take up sounds that traded places since the last look (a move, its undo or redo).
    pub(crate) fn follow_sound_moves(&mut self) {
        let Some(doc) = self.doc.clone() else { return };
        let revision = doc.borrow().revision();
        let seen = &self.group_moves.sounds;
        if seen.generation == self.doc_generation && seen.revision == Some(revision) {
            return;
        }
        let ids: Vec<Vec<u64>> = {
            let d = doc.borrow();
            (0..d.project().groups.len()).map(|g| d.sound_ids(g)).collect()
        };
        let fresh = seen.generation != self.doc_generation || seen.ids.len() != ids.len();
        let was = std::mem::take(&mut self.group_moves.sounds.ids);
        if !fresh {
            for (g, (was, now)) in was.iter().zip(&ids).enumerate() {
                // (Sounds added, gone or replaced aren't a move: nothing to follow.)
                if was.len() != now.len() || now.iter().any(|id| !was.contains(id)) {
                    continue;
                }
                let mut was = was.clone();
                for a in 0..now.len() {
                    if was[a] == now[a] {
                        continue;
                    }
                    let Some(b) = was.iter().position(|id| *id == now[a]) else { continue };
                    self.sounds_traded(g, a, b);
                    was.swap(a, b);
                }
            }
        }
        self.group_moves.sounds = State { generation: self.doc_generation, revision: Some(revision), ids };
    }

    /// Sounds `a` and `b` of group `g` traded places: what the app keeps by a sound's
    /// number goes with them.
    fn sounds_traded(&mut self, g: usize, a: usize, b: usize) {
        let at = |group: usize, s: usize| (group, if group == g { remap(s, a, b) } else { s });
        self.samples.plugins.swap_sounds(g, a, b);
        let chain = |c| match c {
            deckard_doc::Chain::Sound(group, s) => deckard_doc::Chain::Sound(group, at(group, s).1),
            c => c,
        };
        for (c, _, _) in &mut self.editors {
            *c = chain(*c);
        }
        let cached = self.plugin_params.get_mut();
        *cached = std::mem::take(cached).into_iter().map(|((c, s), v)| ((chain(c), s), v)).collect();
        self.fx_meter_view = std::mem::take(&mut self.fx_meter_view).into_iter().map(|((x, s, i), v)| ((x, at(x, s).1, i), v)).collect();
        let channel = |c| match c {
            crate::layout::Channel::Sound(group, s) => crate::layout::Channel::Sound(group, at(group, s).1),
            c => c,
        };
        self.headroom = std::mem::take(&mut self.headroom).into_iter().map(|(c, v)| (channel(c), v)).collect();
        self.peaks = std::mem::take(&mut self.peaks).into_iter().map(|(c, v)| (channel(c), v)).collect();
        self.lit = std::mem::take(&mut self.lit).into_iter().map(|(x, s)| at(x, s)).collect();
        self.loop_lit = std::mem::take(&mut self.loop_lit).into_iter().map(|(x, s)| at(x, s)).collect();
        self.held_pitches = std::mem::take(&mut self.held_pitches).into_iter().map(|((x, s), v)| (at(x, s), v)).collect();
        self.zone_of = self.zone_of.map(|(x, s)| at(x, s));
        self.lane_of = self.lane_of.map(|(x, s)| at(x, s));
        if self.held.is_some_and(|(x, s, _)| x == g && (s == a || s == b)) {
            self.held = None;
        }
        if self.group == g {
            self.sound = remap(self.sound, a, b);
            self.sound_anchor = self.sound_anchor.map(|s| remap(s, a, b));
            for s in &mut self.sound_selection {
                *s = remap(*s, a, b);
            }
        }
        // A full edit uses the moved instances and the new routing graph.
        self.built = None;
    }
}

fn remap(s: usize, a: usize, b: usize) -> usize {
    if s == a {
        b
    } else if s == b {
        a
    } else {
        s
    }
}
