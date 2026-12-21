//! A slot's tags: what Maschine knows of the preset loaded into it (its name, vendor and
//! where it's filed: library, bank, sub-bank), kept in the slot's `sound_info`. The
//! controller's displays show the library's pictures by them: a Kontakt instrument's own,
//! not Kontakt's.

use crate::{Chain, Document, Op};
use mxprj::decode::{Obj, Path, Value};
use mxprj::sound_info::SoundInfo;

/// The tags in a slot's `sound_info` object.
fn read(tags: &Obj) -> Option<SoundInfo> {
    tags.fields.iter().find_map(|(_, v)| match v {
        Value::Bytes(b) => SoundInfo::parse(b).ok(),
        _ => None,
    })
}

impl Document {
    /// Where slot `at` of chain `c` keeps its tags.
    fn slot_tags_path(&self, c: Chain, at: usize) -> Result<Path, String> {
        let chain_path = self.chain_of(c)?;
        let items = self.field_path(&chain_path, &["slots", "objects", "items"])?;
        let slot = [items.as_slice(), &[at as u32]].concat();
        let Some(Value::Obj(ptr)) = self.tree.at(&slot) else { return Err("no such slot".into()) };
        let px = ptr.fields.iter().position(|(n, _)| n == "px").ok_or("bad slot")? as u32;
        let Some(Value::Obj(sl)) = ptr.get("px") else { return Err("bad slot".into()) };
        let path = sl.find_path("sound_info").ok_or("slot without tags")?;
        let mut path = [slot.as_slice(), &[px], &path].concat();
        // (A `scoped_ptr` to them.)
        if let Some(Value::Obj(ptr)) = self.tree.at(&path)
            && let Some(i) = ptr.fields.iter().position(|(n, v)| n == "px" && matches!(v, Value::Obj(_)))
        {
            path.push(i as u32);
        }
        Ok(path)
    }

    /// Where each slot of chain `c`'s preset is filed (library, bank, sub-bank), as its
    /// tags say; empty for a slot without.
    pub fn slot_banks(&self, c: Chain) -> Vec<Vec<String>> {
        let n = self.chain_slots(c).map_or(0, <[_]>::len);
        (0..n)
            .map(|at| match self.slot_tags_path(c, at).ok().and_then(|p| self.tree.at(&p)) {
                Some(Value::Obj(tags)) => read(tags).map(|i| i.bank).unwrap_or_default(),
                _ => Vec::new(),
            })
            .collect()
    }

    /// Tag slot `at` of chain `c` as the preset `name` by `vendor`, filed under `bank`
    /// (library, bank, sub-bank), as Maschine does when it loads a preset into a slot.
    /// One undo step, or a part of a transaction.
    pub fn set_slot_tags(&mut self, c: Chain, at: usize, name: &str, vendor: &str, bank: &[String]) -> Result<(), String> {
        let path = self.slot_tags_path(c, at)?;
        let Some(Value::Obj(tags)) = self.tree.at(&path) else { return Err("bad slot".into()) };
        let mut tags = tags.clone();
        let mut info = read(&tags).unwrap_or_default();
        info.name = name.to_string();
        info.vendor = vendor.to_string();
        info.bank = bank.iter().filter(|b| !b.is_empty()).cloned().collect();
        crate::build::set_blob(&mut tags, &info.to_bytes());
        self.apply("Tag Module", vec![Op::Set { path, value: Value::Obj(tags) }])
    }
}
