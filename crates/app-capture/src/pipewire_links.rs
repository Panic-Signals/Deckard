//! Which links lead into a capture stream, and whether it hears its target and nothing
//! else. Nothing here calls PipeWire, so it is built (and tested) on every OS.

use crate::pipewire_props::prop;
use std::collections::HashMap;
use std::time::Duration;

/// How long after connecting a stream may go without its target's link before it
/// counts as refused (a policy that never links it is told, not waited on for ever).
pub const LINK_WAIT: Duration = Duration::from_secs(3);

/// A link global's (output node, input node).
pub fn link_nodes(props: &[(String, String)]) -> Option<(u32, u32)> {
    let node = |key| prop(props, key)?.trim().parse::<u32>().ok();
    Some((node("link.output.node")?, node("link.input.node")?))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Linked from its target and from nothing else.
    Good,
    /// Not yet linked.
    Wait,
    /// Linked from something else, or still not from its target `LINK_WAIT` after
    /// connecting.
    Refused,
}

#[derive(Default)]
pub struct Links {
    by_id: HashMap<u32, (u32, u32)>,
}

impl Links {
    pub fn add(&mut self, id: u32, output: u32, input: u32) {
        self.by_id.insert(id, (output, input));
    }

    pub fn remove(&mut self, id: u32) {
        self.by_id.remove(&id);
    }

    /// For a capture stream whose node is `own` (`None` until PipeWire gives it) that
    /// should hear `target`, connected `since_connect` ago.
    pub fn verdict(&self, target: u32, own: Option<u32>, since_connect: Duration) -> Verdict {
        let late = since_connect >= LINK_WAIT;
        let Some(own) = own else {
            return if late { Verdict::Refused } else { Verdict::Wait };
        };
        let into = || self.by_id.values().filter(|(_, input)| *input == own);
        if into().any(|(output, _)| *output != target) {
            Verdict::Refused
        } else if into().next().is_some() {
            Verdict::Good
        } else if late {
            Verdict::Refused
        } else {
            Verdict::Wait
        }
    }
}
