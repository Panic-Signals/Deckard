//! Map older factory sample trees to the facets exposed by the Maschine browser.
//! These translations are based on comparing installed files' embedded tags with
//! indexed categories and modes. Labels like "Roll" depend on the complete path.
use super::{ContentKind, ContentMetadata};
use std::collections::BTreeSet;

impl ContentMetadata {
    /// Only a legacy wrapper or a drum path that changes under conversion
    /// identifies a kind. Modern drum tags appear on both loops and one-shots.
    pub fn legacy_sample_kind(&self) -> Option<ContentKind> {
        let mut kind = None;
        for path in &self.types {
            let inferred = match path.first().map(String::as_str) {
                Some("Loops") => ContentKind::Loop,
                Some("One Shots") => ContentKind::OneShot,
                Some("Drums") if sample_path(path, &mut Vec::new()) != *path => ContentKind::OneShot,
                _ => continue,
            };
            if kind.is_some_and(|k| k != inferred) {
                return None;
            }
            kind = Some(inferred);
        }
        kind
    }

    /// Apply to admitted factory rows after file-kind resolution. A bare "Loops"
    /// tag can identify a sample even though it contributes no browser Type.
    pub fn normalize_factory_sample_tags(&mut self, kind: ContentKind) {
        match kind {
            ContentKind::Group | ContentKind::Project => {
                for path in &mut self.types {
                    match path.as_mut_slice() {
                        [genre] if kind == ContentKind::Project && genre == "Urban" => *genre = "Hip Hop".into(),
                        [root, genre] if kind == ContentKind::Group && root == "Kits" && genre == "Urban Kit" => *genre = "Hip Hop".into(),
                        _ => {}
                    }
                }
            }
            ContentKind::Loop | ContentKind::OneShot => {
                if self.characters.iter().any(|tag| tag == "Sequence/Loop") {
                    self.characters.retain(|tag| tag != "Sequence/Loop");
                    mode(&mut self.characters, "Sequenced / Looped");
                }
                let mut types = BTreeSet::new();
                let mut paths_changed = false;
                for path in &self.types {
                    let mapped = sample_path(path, &mut self.characters);
                    paths_changed |= &mapped != path;
                    if !mapped.is_empty() {
                        types.insert(mapped);
                    }
                }
                // Bare NISound attributes can belong to multiple parents even
                // when the companion NKS description lists only one path.
                for (root, leaf, other_root) in
                    [("Drums", "Clap", "Percussion"), ("Percussion", "Bell", "Mallet Instruments"), ("Guitar", "Jazz", "Multitrack")]
                {
                    if self.legacy_attributes.iter().any(|label| label == leaf) && types.contains(&strings(&[root, leaf])) {
                        paths_changed |= types.insert(strings(&[other_root, leaf]));
                    }
                }
                if paths_changed {
                    // Lexical order places a parent immediately before its descendants.
                    self.types.clear();
                    let mut paths = types.into_iter().peekable();
                    while let Some(path) = paths.next() {
                        if !paths.peek().is_some_and(|next| next.starts_with(&path)) {
                            self.types.push(path);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn strings(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|&s| s.to_owned()).collect()
}

fn mode(modes: &mut Vec<String>, name: &str) {
    if !modes.iter().any(|v| v == name) {
        modes.push(name.into());
    }
}

fn sample_path(path: &[String], modes: &mut Vec<String>) -> Vec<String> {
    let labels: Vec<_> = path.iter().map(String::as_str).collect();
    match labels.as_slice() {
        ["Loops", tail @ ..] => loop_path(tail, modes),
        ["One Shots", tail @ ..] => oneshot_path(tail, modes),
        ["Drums", subtype, tail @ ..] => drum_path(subtype, tail, modes),
        _ => path.to_vec(),
    }
}

fn timbre(label: &str) -> bool {
    matches!(label, "Acoustic" | "Analog" | "Digital" | "Dirty" | "Distorted" | "Human" | "Layered" | "Metallic" | "Sub" | "Vinyl")
}

fn drum_path(subtype: &str, leaf: &[&str], modes: &mut Vec<String>) -> Vec<String> {
    let instrument = match subtype {
        "Crash" => "Crash Cymbal",
        "Hihat Closed" => "Hi-Hat Closed",
        "Hihat Open" => "Hi-Hat Open",
        name => name,
    };
    let base = match subtype {
        "Percussion" => strings(&["Percussion"]),
        "Shaker" => strings(&["Percussion", "Shaker"]),
        "Layered" => {
            mode(modes, "Layered");
            strings(&["Drums"])
        }
        _ => strings(&["Drums", instrument]),
    };
    match (subtype, leaf) {
        (_, []) => base,
        (
            "Clap" | "Crash" | "Cymbal" | "Hihat Closed" | "Hihat Open" | "Kick" | "Layered" | "Percussion" | "Shaker" | "Snare" | "Tom",
            [tag],
        ) if timbre(tag) => {
            mode(modes, tag);
            base
        }
        ("Percussion", ["Roll"]) => {
            mode(modes, "Processed");
            base
        }
        ("Percussion", [tag]) => percussion(tag),
        ("Clap", ["Snap"]) => strings(&["Percussion", "Snap"]),
        ("Hihat Closed", ["Pedal"]) => strings(&["Drums", "Hi-Hat Pedal"]),
        ("Hihat Closed", ["Roll"]) => base,
        ("Cymbal", [tag @ ("China" | "Crash" | "Splash" | "Ride")]) => vec!["Drums".into(), format!("{tag} Cymbal")],
        ("Cymbal", ["Ride Bell"]) => strings(&["Drums", "Ride Bell"]),
        ("Snare", [tag @ ("Brush" | "Roll" | "Rimshot" | "Side Stick")]) => vec!["Drums".into(), format!("Snare {tag}")],
        _ => ["Drums", subtype].into_iter().chain(leaf.iter().copied()).map(str::to_owned).collect(),
    }
}

fn percussion(tag: &str) -> Vec<String> {
    strings(&["Percussion", if tag == "Various" { "Other" } else { tag }])
}

fn loop_path(tail: &[&str], modes: &mut Vec<String>) -> Vec<String> {
    match tail {
        ["Percussion", tag] => percussion(tag),
        ["Cymbal", "Analog"] => {
            mode(modes, "Analog");
            strings(&["Drums", "Cymbal"])
        }
        ["Guitar", "Clean"] => {
            mode(modes, "Clean");
            strings(&["Guitar"])
        }
        [instrument @ ("Clap" | "Cymbal" | "Kick" | "Snare" | "Tom")] => strings(&["Drums", instrument]),
        ["HiHats" | "Hihat"] => strings(&["Drums", "Hi-Hat"]),
        ["Hihat Closed"] => strings(&["Drums", "Hi-Hat Closed"]),
        ["Drum"] => strings(&["Drums"]),
        ["Shaker"] => percussion("Shaker"),
        ["Pad"] => strings(&["Synth Pad"]),
        ["Synth"] => strings(&["Synth Misc"]),
        ["Woodwind"] => strings(&["Flute"]),
        _ => simple_sample_path(tail, modes),
    }
}

fn simple_sample_path(tail: &[&str], modes: &mut Vec<String>) -> Vec<String> {
    match tail {
        ["Hit & Stab"] => {
            mode(modes, "Stabs & Hits");
            vec![]
        }
        ["Keys" | "Piano/Keys"] => strings(&["Piano / Keys"]),
        ["Strings"] => strings(&["Bowed Strings"]),
        ["Noise" | "Distortion"] => strings(&["Sound Effects", tail[0]]),
        ["SFX"] => strings(&["Sound Effects"]),
        _ => strings(tail),
    }
}

fn oneshot_path(tail: &[&str], modes: &mut Vec<String>) -> Vec<String> {
    match tail {
        ["Lick"] => {
            mode(modes, "Lick");
            vec![]
        }
        [style @ ("Lick" | "Chord"), instrument] => {
            mode(modes, style);
            match (*style, *instrument) {
                ("Lick", "Synthetic") => {
                    mode(modes, "Synthetic");
                    vec![]
                }
                ("Lick", "Woodwind") | ("Chord", "Various") => vec![],
                ("Chord", "Synthetic") => strings(&["Synth Misc"]),
                (_, "Mallet") => strings(&["Mallet Instruments"]),
                (_, "Oud") => strings(&["Plucked Strings", "Oud"]),
                _ => simple_sample_path(&[instrument], modes),
            }
        }
        ["Click"] => percussion("Click"),
        ["Click", "Rimshot"] => strings(&["Drums", "Snare Rimshot"]),
        ["Metal"] => {
            mode(modes, "Metallic");
            strings(&["Percussion"])
        }
        ["Vocal", "Male"] => strings(&["Vocal", "Male Solo"]),
        ["Vocal", "Female"] => strings(&["Vocal", "Female Solo"]),
        ["Vocal", "Vocoder"] => {
            mode(modes, "Vocoded");
            strings(&["Vocal"])
        }
        ["Scratch"] => strings(&["Sound Effects", "Vinyl"]),
        ["SFX", "Foley"] => strings(&["Sound Effects", "Foley"]),
        [root @ ("Single Note" | "SFX"), tag @ ("Acoustic" | "Analog" | "Digital" | "Synthetic")] => {
            mode(modes, tag);
            simple_sample_path(&[root], modes)
        }
        _ => simple_sample_path(tail, modes),
    }
}

#[cfg(test)]
#[path = "sample_taxonomy_tests.rs"]
mod tests;
