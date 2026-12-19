//! Browser facets observed by pairing installed preset descriptions with their indexed rows.
//! Older SoundInfo lists carry unqualified parent, child and mode labels together. Interpret
//! a child in the scope of its parent: moving Bell to Percussion must not add Mallet Instruments.
use crate::metadata::{ContentKind, ContentMetadata};
use std::collections::BTreeSet;

// Browser type, subtype and character. An empty subtype or character omits that facet.
type Projection<'a> = (&'a str, &'a str, &'a str);

#[derive(Default)]
struct Facets {
    types: BTreeSet<Vec<String>>,
    characters: BTreeSet<String>,
}

impl Facets {
    fn add(&mut self, (parent, child, mode): Projection<'_>) {
        let mut path = vec![parent.to_owned()];
        if !child.is_empty() {
            path.push(child.to_owned());
        }
        self.types.insert(path);
        if !mode.is_empty() {
            self.characters.insert(mode.to_owned());
        }
    }

    fn instrument(&mut self, paths: Vec<Vec<String>>, labels: &BTreeSet<&str>) {
        for &label in labels {
            if let Some(mode) = instrument_mode(label) {
                self.characters.insert(mode.to_owned());
            }
            if !instrument_parent(label) {
                continue;
            }
            let mut has_child = false;
            for child in labels {
                if let Some(projection) = instrument_subtype(label, child) {
                    self.add(projection);
                    has_child = true;
                }
            }
            if !has_child {
                self.add(bare_instrument(label));
            }
        }
        for path in paths {
            match path.as_slice() {
                [parent] if instrument_parent(parent) => {
                    // A legacy child can move to another type entirely. The flat labels
                    // above already account for this parent, including any such moves.
                    if !labels.contains(parent.as_str()) {
                        self.add(bare_instrument(parent));
                    }
                }
                [parent, child] if let Some(projection) = instrument_subtype(parent, child) => self.add(projection),
                _ => {
                    self.types.insert(path);
                }
            }
        }
    }

    fn effect(&mut self, paths: Vec<Vec<String>>, labels: &BTreeSet<&str>) {
        let mut resolved_families = BTreeSet::new();
        for &label in labels {
            if let Some((family, ty, sub)) = legacy_effect_subtype(label)
                && labels.contains(family)
            {
                self.add((ty, sub, ""));
                resolved_families.insert(family);
            }
        }
        for &label in labels {
            if !resolved_families.contains(label)
                && let Some(projection) = effect_label(label)
            {
                self.add(projection);
            }
        }
        // Maschine lists this unqualified legacy pair under both Multi-FX and Pitch Shift.
        // A named filter (e.g. Notch Filter) contributes its own subtype instead.
        if paths.is_empty() && labels.len() == 2 && labels.contains("Filter/EQ") && labels.contains("Pitch Shift") {
            self.add(("Multi-FX", "", ""));
        }
        for path in paths {
            let projection = match path.as_slice() {
                [label] if resolved_families.contains(label.as_str()) => continue,
                [label] => effect_label(label),
                [parent, child] => match (parent.as_str(), child.as_str()) {
                    ("Filter/EQ", "EQ") => Some(("EQ", "Classic", "")),
                    ("Distortion", "Analog") if labels.contains("Distortion") => Some(("Distortion", "Distortion", "")),
                    ("Delay", "Modulated/FX Delay")
                    | ("Reverb", "Halls" | "Modulated/FX Reverb")
                    | ("Phaser/Flanger", "Single Stage Phaser") => effect_label(child),
                    _ => None,
                },
                _ => None,
            };
            if let Some(projection) = projection {
                self.add(projection);
            } else {
                self.types.insert(path);
            }
        }
    }
}

impl ContentMetadata {
    /// Combine typed facets (embedded or inherited from a preset database) and legacy
    /// attributes. Leave unknown typed tags intact and retain the original flat attributes.
    pub fn normalize_preset_tags(&mut self, kind: ContentKind) {
        if !matches!(kind, ContentKind::Instrument | ContentKind::Effect) {
            return;
        }
        let labels = self.legacy_attributes.iter().map(|s| s.trim()).collect();
        let mut facets = Facets::default();
        for mode in self.characters.drain(..) {
            if kind == ContentKind::Instrument
                && let Some(alias) = instrument_alias(&mode)
            {
                facets.characters.insert(alias.to_owned());
            } else {
                facets.characters.insert(mode);
            }
        }
        let paths = std::mem::take(&mut self.types);
        if kind == ContentKind::Instrument {
            facets.instrument(paths, &labels);
        } else {
            facets.effect(paths, &labels);
        }
        // Each explicit path can contribute a facet even when it prefixes another path
        // in the source vocabulary. Drop redundant ancestors only after conversion.
        let mut paths = facets.types.into_iter().peekable();
        while let Some(path) = paths.next() {
            if paths.peek().is_none_or(|next| !next.starts_with(&path)) {
                self.types.push(path);
            }
        }
        self.characters = facets.characters.into_iter().collect();
    }
}

fn instrument_alias(label: &str) -> Option<&'static str> {
    match label {
        "Glide/Pitch Mod" => Some("Glide / Pitch Mod"),
        "Long/Evolving" => Some("Evolving"),
        "Sequence/Loop" => Some("Sequenced / Looped"),
        _ => None,
    }
}

fn instrument_mode(label: &str) -> Option<&str> {
    match label {
        "Additive" | "Arpeggiated" | "Chord" | "Dry" | "FM" | "Granular" | "Long Release" | "Monophonic" | "Percussive"
        | "Physical Model" | "Processed" | "Sample-based" | "Slow Attack" | "Surround" | "Synthetic" | "Tempo-synced" => Some(label),
        _ => instrument_alias(label),
    }
}

fn bare_instrument(parent: &str) -> Projection<'_> {
    match parent {
        "Kits" => ("Drums", "Kit", ""),
        "Piano/Keys" => ("Piano / Keys", "", ""),
        _ => (parent, "", ""),
    }
}

fn effect_label(label: &str) -> Option<Projection<'_>> {
    Some(match label {
        "Amp Simulator" => ("Amps & Cabinets", "Crunch", ""),
        "Chorus" => ("Modulation", "Chorus", ""),
        "Comb Filter" => ("Filter", "Comb", ""),
        "Combination" => ("Multi-FX", "", ""),
        "Delay" | "Distortion" | "Dynamics" | "Reverb" => (label, "", ""),
        "Enhancer" => ("Character", "Enhancer", ""),
        "Granular Shifter" => ("Pitch", "Granular", ""),
        "Halls" => ("Reverb", "Hall", ""),
        "Modulated/FX Delay" => ("Delay", "Modulated", ""),
        "Modulated/FX Reverb" => ("Reverb", "Creative", ""),
        "Pitch Shift" => ("Pitch", "Pitch Shift", ""),
        "Re-Sampler" => ("Specialized", "Resample", ""),
        "Resonator" => ("Pitch", "Resonator", ""),
        "Single Stage Phaser" => ("Modulation", "Phaser", ""),
        "Speaker Simulator" => ("Distortion", "Speaker", ""),
        _ => return None,
    })
}

// Old SoundInfo puts these child labels beside their processor family.
// In particular, Filter/EQ and Pitch Shift each span several current types.
fn legacy_effect_subtype(child: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match child {
        "Space Echo" => ("Delay", "Delay", "Tape"),
        "Spectral Delay" => ("Delay", "Specialized", "Spectral"),
        "Distorted" => ("Distortion", "Distortion", "Distortion"),
        "Overdrive" => ("Distortion", "Distortion", "Overdrive"),
        "Tube Saturation" => ("Distortion", "Distortion", "Tube"),
        "Frequency Modulation" => ("Distortion", "Modulation", "FM"),
        "Multi Band Compressor" => ("Dynamics", "Dynamics", "Multi Band"),
        "Limiter" => ("Dynamics", "Dynamics", "Limiter"),
        "Amplitude Modulation" => ("Dynamics", "Modulation", "AM"),
        "Tremolo" => ("Dynamics", "Modulation", "Tremolo"),
        "Bandpass Filter" => ("Filter/EQ", "Filter", "Bandpass"),
        "Highpass Filter" => ("Filter/EQ", "Filter", "High-Pass"),
        "Notch Filter" => ("Filter/EQ", "Filter", "Notch"),
        "Wah Wah" => ("Filter/EQ", "Filter", "Wah-Wah"),
        "Gate" => ("Gate/NR", "Dynamics", "Gate"),
        "Formant Shifter" => ("Pitch Shift", "Multi-FX", "Special FX"),
        "Granular Shifter" => ("Pitch Shift", "Pitch", "Granular"),
        "Plates" => ("Reverb", "Reverb", "Plate"),
        "Post Production Reverb" => ("Reverb", "Reverb", "Post-Production"),
        "Spring Reverb" => ("Reverb", "Reverb", "Spring"),
        "Single Tap Delay" => ("Delay", "Delay", "Digital"),
        "Multi Tap Delay" => ("Delay", "Delay", "Multi-Tap"),
        "Single Band Compressor" => ("Dynamics", "Dynamics", "Compressor"),
        "Expander" => ("Dynamics", "Dynamics", "Expander"),
        "Transient Shaper" => ("Dynamics", "Dynamics", "Transient Shaper"),
        "Lowpass Filter" => ("Filter/EQ", "Filter", "Low-Pass"),
        "Auto Filter" => ("Filter/EQ", "Filter", "Modulated"),
        "Parametric EQ" => ("Filter/EQ", "EQ", "Classic"),
        "Bit Reduction" => ("Lo-Fi", "Distortion", "Bit Crusher"),
        "Stereo Enhancer" | "Panning Rotator" => ("Panning", "Utilities", "Imaging"),
        "Discreet Flanger" | "Jet Flanger" => ("Phaser/Flanger", "Modulation", "Flanger"),
        "Multi Stage Phaser" => ("Phaser/Flanger", "Modulation", "Phaser"),
        "Frequency Shifter" => ("Pitch Shift", "Modulation", "Frequency Shift"),
        "Rooms" => ("Reverb", "Reverb", "Room"),
        _ => return None,
    })
}

fn instrument_parent(parent: &str) -> bool {
    matches!(
        parent,
        "Bass"
            | "Bowed Strings"
            | "Brass"
            | "Drums"
            | "Flute"
            | "Guitar"
            | "Kits"
            | "Mallet Instruments"
            | "Multitrack"
            | "Organ"
            | "Percussion"
            | "Piano/Keys"
            | "Plucked Strings"
            | "Reed Instruments"
            | "Sound Effects"
            | "Soundscapes"
            | "Synth Lead"
            | "Synth Misc"
            | "Synth Pad"
            | "Vocal"
    )
}

fn instrument_subtype<'a>(parent: &'a str, child: &'a str) -> Option<Projection<'a>> {
    Some(match (parent, child) {
        ("Bass", "Analog Bass") => (parent, "Synth", "Analog"),
        ("Bass", "Digital Bass") => (parent, "Synth", "Digital"),
        ("Bass", "Sub Bass" | "Sub bass") => (parent, "Synth", "Sub"),
        ("Bass", "Distorted Bass") => (parent, "", "Distorted"),
        ("Bass", "Bass Line") => (parent, "Line", ""),
        ("Bass", "Fingered Bass") => (parent, "Fingered", ""),
        ("Bass", "Fretless Bass") => (parent, "Fretless", ""),
        ("Bass", "Picked Bass") => (parent, "Picked", ""),
        ("Bass", "Slapped Bass") => (parent, "Slapped", ""),
        ("Bass", "Upright Bass") => (parent, "Upright", ""),
        ("Bowed Strings", "Cello" | "Double Bass" | "Viola" | "Violin") => (parent, child, ""),
        ("Bowed Strings", "String Ensemble") => (parent, "Ensemble", ""),
        ("Bowed Strings", "Synth Strings") => (parent, "Synth", "Synthetic"),
        ("Brass", "French Horn" | "Trombone" | "Trumpet" | "Tuba") => (parent, child, ""),
        ("Brass", "Brass Ensemble") => (parent, "Ensemble", ""),
        ("Brass", "Synthetic Brass") => (parent, "Synth", "Synthetic"),
        ("Drums", "Acoustic Drum Kit") => (parent, "Kit", "Acoustic"),
        ("Drums", "Analog Drum Kit") => (parent, "Kit", "Analog"),
        ("Drums", "Digital Drum Kit") => (parent, "Kit", "Digital"),
        ("Drums", "Urban Drum Kit") => (parent, "Kit", "Hip Hop / Trap"),
        ("Drums", "Vinyl Drum Kit") => (parent, "Kit", "Vinyl"),
        ("Drums", "Closed Hihat") => (parent, "Hi-Hat Closed", ""),
        ("Drums", "Open Hihat") => (parent, "Hi-Hat Open", ""),
        ("Drums", "Kick Drum") => (parent, "Kick", ""),
        ("Drums", "Snare Drum") => (parent, "Snare", ""),
        ("Drums", "Ride") => (parent, "Ride Cymbal", ""),
        ("Drums", "Cymbal" | "Drum Pattern" | "Sliced Drum Loop" | "Tom") => (parent, child, ""),
        ("Flute", "Airy Flute") => (parent, "", "Airy"),
        ("Flute", "Didgeridoo" | "Pan Pipe" | "Whistle") => (parent, child, ""),
        ("Flute", "Synthetic Flute") => (parent, "Synth", "Synthetic"),
        ("Guitar", "Acoustic Guitar") => (parent, "Acoustic", "Acoustic"),
        ("Guitar", "Classical Guitar") => (parent, "Classical", ""),
        ("Guitar", "Clean E-Guitar") => (parent, "Electric", "Clean"),
        ("Guitar", "Digital Guitar") => (parent, "", "Digital"),
        ("Guitar", "Distorted E-Guitar") => (parent, "Electric", "Distorted"),
        ("Guitar", "Jazz Guitar") => (parent, "Jazz", ""),
        ("Kits", "Acoustic Kit") => ("Drums", "Kit", "Acoustic"),
        ("Kits", "Analog Kit") => ("Drums", "Kit", "Analog"),
        ("Kits", "Digital Kit") => ("Drums", "Kit", "Digital"),
        ("Kits", "Drumsynth Kit") => ("Drums", "Kit", "Synthetic"),
        ("Kits", "Melodic Kit") => ("Drums", "Kit", "Melodic"),
        ("Kits", "Perc Kit") => ("Percussion", "Kit", ""),
        ("Kits", "Special Kit") => ("Drums", "Kit", "Sample-based"),
        ("Kits", "Urban Kit") => ("Drums", "Kit", "Hip Hop / Trap"),
        ("Kits", "Vinyl Kit") => ("Drums", "Kit", "Vinyl"),
        ("Mallet Instruments", "Bell") => ("Percussion", child, ""),
        ("Mallet Instruments", "Celesta") => ("Piano / Keys", child, ""),
        ("Mallet Instruments", "Chime" | "Glockenspiel" | "Gong" | "Marimba" | "Vibraphone" | "Xylophone") => (parent, child, ""),
        ("Mallet Instruments", "Other Mallet") => (parent, "Other", ""),
        ("Multitrack", "Ambient/Electronica") => (parent, "Ambient / Electronica", ""),
        ("Multitrack", "Avantgarde" | "Film Music" | "House" | "Industrial" | "Pop" | "Rock") => (parent, child, ""),
        ("Multitrack", "Dance/Trance") => (parent, "Dance / Trance", ""),
        ("Multitrack", "Drum&Bass/Breaks") => (parent, "Drum & Bass / Breaks", ""),
        ("Multitrack", "HipHop/Downbeat") => (parent, "Hip Hop / Downbeat", ""),
        ("Multitrack", "Reggae/Dub") => (parent, "Reggae / Dub", ""),
        ("Multitrack", "Techno/Electro") => (parent, "Techno / Electro", ""),
        ("Organ", "Accordion") => (parent, child, ""),
        ("Organ", "Digital Organ") => (parent, "Synth", "Digital"),
        ("Organ", "Electric Organ") => (parent, "Electric", ""),
        ("Organ", "Other Organ") => (parent, "Other", ""),
        ("Organ", "Pipe Organ") => (parent, "Pipe", ""),
        ("Organ", "Reed Organ") => (parent, "Reed", ""),
        ("Percussion", "Acoustic Perc Kit") => (parent, "Kit", "Acoustic"),
        ("Percussion", "Bongo" | "Conga" | "Cowbell" | "Shaker" | "Small Metal" | "Timpani") => (parent, child, ""),
        ("Percussion", "Clap") => ("Drums", child, ""),
        ("Percussion", "Darbuka") => (parent, "Darabuka", ""),
        ("Percussion", "Other Percussion") => (parent, "Other", ""),
        ("Percussion", "Percussion Loop") => (parent, "Loop", ""),
        ("Percussion", "Synthetic Perc Kit") => (parent, "Kit", "Synthetic"),
        ("Percussion", "Wooden") => (parent, "Wood", ""),
        ("Piano/Keys", "Clavinet" | "Electric Piano" | "Grand Piano" | "Harpsichord" | "Upright Piano") => ("Piano / Keys", child, ""),
        ("Piano/Keys", "Digital Piano") => ("Piano / Keys", child, "Digital"),
        ("Piano/Keys", "Other Piano/Keys") => ("Piano / Keys", "Other Piano / Keys", ""),
        ("Plucked Strings", "Banjo" | "Harp" | "Koto" | "Mandolin" | "Sitar") => (parent, child, ""),
        ("Plucked Strings", "Other Plucked Strings" | "Other Plucked") => (parent, "Other", ""),
        ("Reed Instruments", "Bassoon" | "Clarinet" | "Harmonica" | "Melodica" | "Oboe" | "Saxophone" | "Wind Ensemble") => {
            (parent, child, "")
        }
        ("Reed Instruments", "Synthetic Reed") => (parent, "Synth", "Synthetic"),
        ("Sound Effects", "Big & Bad" | "Machines" | "Metal" | "Nature" | "Noise" | "Other FX" | "Shots" | "Vinyl" | "Water") => {
            (parent, child, "")
        }
        (
            "Soundscapes",
            "Ambivalent" | "Destructive" | "Gloomy" | "Heavenly" | "Hypnotizing" | "Insanity" | "Peaceful" | "Wind & Noise",
        ) => (parent, child, ""),
        ("Synth Lead", "Classic Mono Lead") => (parent, "Classic Mono", ""),
        ("Synth Lead", "Classic Poly Lead") => (parent, "Classic Poly", ""),
        ("Synth Lead", "Dirty Lead") => (parent, "", "Dirty"),
        ("Synth Lead", "Huge Lead") => (parent, "", "Huge"),
        ("Synth Lead", "Other Lead") => (parent, "Other", ""),
        ("Synth Lead", "Soft Lead") => (parent, "Soft", ""),
        ("Synth Lead", "Sync Lead") => (parent, "Sync", ""),
        ("Synth Lead", "Vox Lead") => (parent, "Vox", ""),
        ("Synth Misc", "Classic Synth") => (parent, "Classic", ""),
        ("Synth Misc", "FX Synth") => (parent, "FX", ""),
        ("Synth Misc", "Melodic Sequences" | "Other Sequences" | "Sweeps & Swells") => (parent, child, ""),
        ("Synth Misc", "Percussive Synth") => (parent, "Percussive", ""),
        ("Synth Misc", "Stabs & Hits") => (parent, "", "Stabs & Hits"),
        ("Synth Pad", "Airy Pad") => (parent, "", "Airy"),
        ("Synth Pad", "Basic Pad") => (parent, "Basic", ""),
        ("Synth Pad", "Bright Pad") => (parent, "", "Bright"),
        ("Synth Pad", "Chime Pad") => (parent, "Chime", ""),
        ("Synth Pad", "Chord Pad") => (parent, "", "Chord"),
        ("Synth Pad", "Deep Pad") => (parent, "", "Deep"),
        ("Synth Pad", "Dirty Pad") => (parent, "", "Dirty"),
        ("Synth Pad", "Evolving Pad") => (parent, "", "Evolving"),
        ("Synth Pad", "Layered Pad") => (parent, "", "Layered"),
        ("Synth Pad", "Other Pad") => (parent, "Other", ""),
        ("Vocal", "Female Choir" | "Male Choir" | "Mixed Choir" | "Solo Voice" | "Synth Choir") => (parent, child, ""),
        ("Vocal", "Vocoded") => (parent, "", "Vocoded"),
        _ => return None,
    })
}
