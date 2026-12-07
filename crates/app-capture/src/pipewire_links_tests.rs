//! Telling whether a capture stream is linked to its target, and only to it.

use crate::pipewire_links::{LINK_WAIT, Links, Verdict, link_nodes};
use std::time::Duration;

fn props(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

const FIREFOX: u32 = 70;
const MIC: u32 = 40;
const OURS: u32 = 90;
const SOON: Option<Duration> = Some(Duration::from_millis(200));
const LATE: Option<Duration> = Some(LINK_WAIT);

#[test]
fn a_link_global_names_its_nodes() {
    assert_eq!(link_nodes(&props(&[("link.output.node", "70"), ("link.input.node", "90")])), Some((70, 90)));
    assert_eq!(link_nodes(&props(&[("link.output.node", "70")])), None);
    assert_eq!(link_nodes(&props(&[("link.output.node", "x"), ("link.input.node", "90")])), None);
}

#[test]
fn linked_from_the_target_is_good() {
    let mut l = Links::default();
    l.add(1, FIREFOX, OURS);
    // Several ports: several links between the same nodes.
    l.add(2, FIREFOX, OURS);
    assert_eq!(l.verdict(FIREFOX, Some(OURS), SOON), Verdict::Good);
    assert_eq!(l.verdict(FIREFOX, Some(OURS), LATE), Verdict::Good);
}

#[test]
fn unlinked_waits_then_is_refused() {
    let mut l = Links::default();
    l.add(1, FIREFOX, 55);
    assert_eq!(l.verdict(FIREFOX, Some(OURS), None), Verdict::Wait);
    assert_eq!(l.verdict(FIREFOX, Some(OURS), SOON), Verdict::Wait);
    assert_eq!(l.verdict(FIREFOX, Some(OURS), LATE), Verdict::Refused);
    assert_eq!(l.verdict(FIREFOX, None, SOON), Verdict::Wait);
    assert_eq!(l.verdict(FIREFOX, None, LATE), Verdict::Refused);
}

#[test]
fn any_other_source_is_refused_at_once() {
    let mut l = Links::default();
    l.add(1, MIC, OURS);
    assert_eq!(l.verdict(FIREFOX, Some(OURS), None), Verdict::Refused);
    l.add(2, FIREFOX, OURS);
    assert_eq!(l.verdict(FIREFOX, Some(OURS), SOON), Verdict::Refused);
    l.remove(1);
    assert_eq!(l.verdict(FIREFOX, Some(OURS), SOON), Verdict::Good);
}

#[test]
fn a_removed_link_is_forgotten() {
    let mut l = Links::default();
    l.add(1, FIREFOX, OURS);
    l.remove(1);
    l.remove(99);
    assert_eq!(l.verdict(FIREFOX, Some(OURS), SOON), Verdict::Wait);
}
