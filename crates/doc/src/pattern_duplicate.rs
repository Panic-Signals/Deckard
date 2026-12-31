//! Copy sequence payloads within one group so the events retain their take and
//! parameter bindings. A copied event has its own identity and node marker.
use crate::notes::{Edits, Item, events_with, items_of};
use crate::{Document, Op, Target};
use mxprj::decode::{Path, Value};
use std::collections::HashMap;

const LABEL: &str = "Duplicate Pattern";

impl Document {
    pub(crate) fn copy_pattern_sequences(&mut self, g: usize, from: usize, to: usize) -> Result<(), String> {
        let paths = self.object_paths();
        let source = self.group_sequence(g, from, &paths)?;
        let target = self.group_sequence(g, to, &paths)?;
        if let Some(target) = target {
            let items = self.copy_sequence_items(source.as_ref(), &paths)?;
            self.set_sequence_items(&target, items)?;
        } else if source.is_some() {
            return Err("target pattern has no group sequence".into());
        }
        self.copy_sound_sequences(g, from, to)
    }

    pub(crate) fn copy_sound_sequences(&mut self, g: usize, from: usize, to: usize) -> Result<(), String> {
        for s in 0..self.project.groups[g].sounds.len() {
            let paths = self.object_paths();
            let (_, _, source) = self.sequence_of(g, from, s, &paths)?;
            let (entries, entry, target) = self.sequence_of(g, to, s, &paths)?;
            if source.is_none() && target.is_none() {
                continue;
            }
            let items = self.copy_sequence_items(source.as_ref(), &paths)?;
            if let Some(target) = target {
                self.set_sequence_items(&target, items)?;
            } else if !items.is_empty() {
                let ops = self.create_sequence_with(g, s, &entries, entry, &Edits::default(), items, &paths)?;
                self.apply(LABEL, ops)?;
            }
        }
        Ok(())
    }

    fn group_sequence(&self, g: usize, p: usize, paths: &HashMap<u64, Path>) -> Result<Option<Path>, String> {
        let pattern = self.owner(Target::Pattern(g, p)).ok_or("no such pattern")?;
        let seq = self.field_path(&pattern, &["sequence"])?;
        match self.tree.at(&seq) {
            Some(Value::Obj(_)) => Ok(Some(seq)),
            Some(Value::Ref(id)) => paths.get(id).cloned().map(Some).ok_or("sequence not found".into()),
            _ => Ok(None),
        }
    }

    fn copy_sequence_items(&mut self, source: Option<&Path>, paths: &HashMap<u64, Path>) -> Result<Vec<Item>, String> {
        let Some(source) = source else { return Ok(Vec::new()) };
        let path = self.field_path(source, &["events"])?;
        let events = self.obj_by_path(&path).ok_or("sequence without events")?;
        items_of(events)?
            .into_iter()
            .map(|item| {
                let event = self.event_obj(&item.event, paths).ok_or("event without a payload")?.clone();
                let Value::Obj(mut timed) = item.event else { return Err("bad timed event".into()) };
                *timed.get_mut("event").ok_or("missing timed event")? = Value::Obj(event);
                Ok(Item { event: self.fresh_copy(&Value::Obj(timed)), node: self.new_node()? })
            })
            .collect()
    }

    fn set_sequence_items(&mut self, sequence: &Path, items: Vec<Item>) -> Result<(), String> {
        let path = self.field_path(sequence, &["events"])?;
        let events = self.obj_by_path(&path).ok_or("sequence without events")?;
        let mut events = events_with(events, &items);
        if let Some(reorder) = events.get_mut("reorder") {
            *reorder = Value::Null;
        }
        let current = self.field_path(sequence, &["current"])?;
        self.apply(LABEL, vec![Op::Set { path, value: Value::Obj(events) }, Op::Set { path: current, value: Value::Null }])
    }
}
