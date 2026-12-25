//! Reorder intact Sound objects within their Group (as `group_move` does Groups).
//! Patterns, routing and macros refer to a sound's object identity, so its notes and
//! routes go with it; only what the group keeps by position needs moving: its saved
//! routing (`sound_configs`), its browser handles and the LFOs' triggers.
use crate::{Document, Op, Target};
use mxprj::decode::Value;

impl Document {
    /// Stable identities of group `g`'s sounds in slot order, for consumers keeping
    /// session-only state (empty when there's no such group).
    pub fn sound_ids(&self, g: usize) -> Vec<u64> {
        let Some(group) = self.addresses.groups.get(g) else { return Vec::new() };
        group
            .sounds
            .iter()
            .map(|s| match self.tree.at(s) {
                Some(Value::Obj(o)) => o.oid.unwrap_or(0),
                _ => 0,
            })
            .collect()
    }

    /// Trade two complete Sounds of group `g` in one undoable edit. Names, colours,
    /// notes and routes travel with their sound. No objects are copied or
    /// re-identified.
    pub fn swap_sounds(&mut self, g: usize, a: usize, b: usize) -> Result<(), String> {
        let n = self.project().groups.get(g).ok_or("no such group")?.sounds.len();
        if a >= n || b >= n {
            return Err("no such sound".into());
        }
        if a == b {
            return Ok(());
        }
        let group = self.owner(Target::Group(g)).ok_or("no such group")?;
        let mut ops = Vec::new();
        for list in [&["sounds", "objects", "items"][..], &["sound_configs", "items"][..]] {
            // (A group saved without a config for each sound keeps what it has.)
            let Ok(path) = self.field_path(&group, list) else { continue };
            let mut items = self.items(&path)?;
            if items.len() > a.max(b) {
                items.swap(a, b);
                ops.push(Op::Set { path, value: Value::List(items) });
            }
        }
        if ops.is_empty() {
            return Err("the group has no sound list".into());
        }
        if let Ok(qb) = self.field_path(&group, &["quick_browse"])
            && let Some(Value::Obj(mut handles)) = self.tree.at(&qb).cloned()
        {
            let ia = handles.fields.iter().position(|(k, _)| k == &format!("sound{a}"));
            let ib = handles.fields.iter().position(|(k, _)| k == &format!("sound{b}"));
            if let (Some(ia), Some(ib)) = (ia, ib) {
                let va = handles.fields[ia].1.clone();
                handles.fields[ia].1 = handles.fields[ib].1.clone();
                handles.fields[ib].1 = va;
                ops.push(Op::Set { path: qb, value: Value::Obj(handles) });
            }
        }
        self.transaction("Move Sound", |d| {
            d.apply("Move Sound", ops)?;
            d.fix_lfo_triggers(|x, s| {
                Some((
                    x,
                    if x != g {
                        s
                    } else if s == a {
                        b
                    } else if s == b {
                        a
                    } else {
                        s
                    },
                ))
            })
        })
    }
}
