//! Reading the plug-in cache (`plugins.txt`) back for a rescan.

use super::{Entry, Kind, known_bundles, without_repeats};

fn entry(kind: Kind, name: &str, location: &str) -> Entry {
    Entry { kind, vendor: String::new(), name: name.into(), instrument: false, location: location.into(), cid: String::new() }
}

fn cache(entries: &[Entry]) -> String {
    let lines: Vec<String> = entries.iter().map(Entry::to_line).collect();
    let (vst3, other) = lines.split_at(1);
    format!("#bundle\ta.vst3\t5-1+0-0\n{}\n#other\t\t0\n{}\n", vst3.join("\n"), other.join("\n"))
}

/// The VST2s and Audio Units after `#other` aren't the last bundle's: taken as its
/// cached classes, each rescan listed them once more.
#[test]
fn the_plug_ins_after_other_are_not_the_last_bundles() {
    let entries = [entry(Kind::Vst3, "A", "a.vst3"), entry(Kind::Vst2, "B", "/VST/B.vst"), entry(Kind::AudioUnit, "C", "aufx Cccc Vend")];
    let known = known_bundles(&cache(&entries));
    assert_eq!(known, vec![("a.vst3".to_string(), "5-1+0-0".to_string(), vec![entries[0].clone()])]);
}

/// A cache written before the fix repeats every VST2 and AU: loaded, each is there once.
#[test]
fn a_cache_with_repeats_loads_each_plug_in_once() {
    let (a, b, c) = (entry(Kind::Vst3, "A", "a.vst3"), entry(Kind::Vst2, "B", "/VST/B.vst"), entry(Kind::AudioUnit, "C", "aufx C V"));
    let loaded = without_repeats(vec![a.clone(), b.clone(), c.clone(), b.clone(), c.clone(), b.clone()]);
    assert_eq!(loaded, vec![a, b, c]);
}
