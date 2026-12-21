use super::ContentMetadata;

// The older tag vocabulary used by the inspected NI presets. Use a narrow subset:
// some labels (Bass, Guitar, Organ, and others) can be both a Type and a Mode.
const KNOWN_TYPES: &[(&str, &[&str])] = &[
    ("Bass", &["Analog Bass", "Digital Bass", "Distorted Bass", "Sub Bass"]),
    ("Drums", &["Acoustic Drum Kit", "Analog Drum Kit", "Digital Drum Kit"]),
    ("Percussion", &[]),
    ("Piano/Keys", &[]),
    ("Sound Effects", &[]),
    ("Soundscapes", &[]),
    ("Synth Lead", &[]),
    ("Synth Misc", &[]),
    ("Synth Pad", &["Deep Pad"]),
];
const KNOWN_MODES: &[&str] = &[
    "Arpeggiated",
    "Dry",
    "FM",
    "Glide/Pitch Mod",
    "Mastering",
    "Monophonic",
    "Percussive",
    "Processed",
    "Sample-based",
    "Synthetic",
    "Tempo-synced",
];

impl ContentMetadata {
    /// Fill any remaining tag fields with a small set of unambiguous legacy labels.
    /// Consult optional product databases only for fields that remain empty.
    pub fn fill_known_legacy_tags(&mut self) {
        let has = |tag: &str| self.legacy_attributes.iter().any(|value| value.trim().eq_ignore_ascii_case(tag));
        if self.types.is_empty() {
            for &(kind, subtypes) in KNOWN_TYPES.iter().filter(|(kind, _)| has(kind)) {
                let start = self.types.len();
                self.types.extend(subtypes.iter().filter(|tag| has(tag)).map(|&tag| vec![kind.into(), tag.into()]));
                // Only a matching subtype resolves the ambiguous bare "Bass" label.
                if self.types.len() == start && kind != "Bass" {
                    self.types.push(vec![kind.into()]);
                }
            }
        }
        if self.characters.is_empty() {
            self.characters.extend(KNOWN_MODES.iter().filter(|tag| has(tag)).map(|&tag| tag.into()));
        }
    }
}

#[path = "preset_taxonomy.rs"]
mod preset_taxonomy;

#[cfg(test)]
#[path = "preset_taxonomy_tests.rs"]
mod preset_taxonomy_tests;
