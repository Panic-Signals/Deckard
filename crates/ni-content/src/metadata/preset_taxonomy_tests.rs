use crate::metadata::{ContentKind, ContentMetadata};

fn attrs<const N: usize>(values: [&str; N]) -> Vec<String> {
    values.map(str::to_owned).into()
}

#[test]
fn older_instrument_attributes_contribute_alongside_explicit_facets() {
    let mut m = ContentMetadata {
        types: vec![attrs(["Synth Misc"]), attrs(["Custom", "Detail"])],
        characters: attrs(["Layered"]),
        legacy_attributes: attrs(["Synth Misc", "FX Synth", "Sequence/Loop", "Future attribute"]),
        ..Default::default()
    };
    m.normalize_preset_tags(ContentKind::Instrument);
    assert_eq!(m.types, [attrs(["Custom", "Detail"]), attrs(["Synth Misc", "FX"])]);
    assert_eq!(m.characters, ["Layered", "Sequenced / Looped"]);
    assert!(m.legacy_attributes.iter().any(|a| a == "Future attribute"));
}

#[test]
fn reclassified_children_replace_their_obsolete_parent_and_keep_other_branches() {
    let mut m =
        ContentMetadata { legacy_attributes: attrs(["Mallet Instruments", "Bell", "Marimba", "Percussion", "Clap"]), ..Default::default() };
    m.normalize_preset_tags(ContentKind::Instrument);
    assert_eq!(m.types, [attrs(["Drums", "Clap"]), attrs(["Mallet Instruments", "Marimba"]), attrs(["Percussion", "Bell"])]);
}

#[test]
fn structured_kit_subtype_contributes_both_type_and_character() {
    let mut m = ContentMetadata {
        types: vec![attrs(["Kits", "Special Kit"]), attrs(["Kits", "Artist Kit"])],
        characters: attrs(["Dry"]),
        ..Default::default()
    };
    m.normalize_preset_tags(ContentKind::Instrument);
    assert_eq!(m.types, [attrs(["Drums", "Kit"]), attrs(["Kits", "Artist Kit"])]);
    assert_eq!(m.characters, ["Dry", "Sample-based"]);
}

#[test]
fn old_product_database_labels_and_duplicate_flat_labels_have_one_result() {
    let mut m = ContentMetadata {
        types: vec![attrs(["Bass", "Analog Bass"]), attrs(["Bass", "Sub Bass"])],
        characters: attrs(["Long/Evolving", "Glide/Pitch Mod"]),
        legacy_attributes: attrs(["Bass", "Analog Bass", "Sub Bass"]),
        ..Default::default()
    };
    m.normalize_preset_tags(ContentKind::Instrument);
    assert_eq!(m.types, [attrs(["Bass", "Synth"])]);
    assert_eq!(m.characters, ["Analog", "Evolving", "Glide / Pitch Mod", "Sub"]);
    let once = m.clone();
    m.normalize_preset_tags(ContentKind::Instrument);
    assert_eq!(m, once);
}

#[test]
fn effects_keep_effect_modes_and_resolve_processor_types() {
    let mut m = ContentMetadata {
        types: vec![attrs(["Reverb", "Modulated/FX Reverb"])],
        characters: attrs(["Bass", "Sequence/Loop"]),
        legacy_attributes: attrs(["Comb Filter", "Filter/EQ", "Combination", "Resonator"]),
        ..Default::default()
    };
    m.normalize_preset_tags(ContentKind::Effect);
    assert_eq!(m.types, [attrs(["Filter", "Comb"]), attrs(["Multi-FX"]), attrs(["Pitch", "Resonator"]), attrs(["Reverb", "Creative"])]);
    assert_eq!(m.characters, ["Bass", "Sequence/Loop"]);
}

#[test]
fn unknown_structured_paths_survive_alongside_known_subtype_migrations() {
    let mut m = ContentMetadata {
        types: vec![attrs(["Synth Misc", "Stabs & Hits"]), attrs(["Synth Misc", "Future", "Variant"])],
        characters: attrs(["Long/Evolving", "My mode"]),
        ..Default::default()
    };
    m.normalize_preset_tags(ContentKind::Instrument);
    assert_eq!(m.types, [attrs(["Synth Misc", "Future", "Variant"])]);
    assert_eq!(m.characters, ["Evolving", "My mode", "Stabs & Hits"]);
}

#[test]
fn explicit_parent_remains_when_its_child_moves_to_another_type() {
    let mut m = ContentMetadata { types: vec![attrs(["Mallet Instruments"]), attrs(["Mallet Instruments", "Bell"])], ..Default::default() };
    m.normalize_preset_tags(ContentKind::Instrument);
    assert_eq!(m.types, [attrs(["Mallet Instruments"]), attrs(["Percussion", "Bell"])]);
}

#[test]
fn older_effect_attributes_resolve_to_browser_processor_types() {
    for (labels, expected) in [
        (["Delay", "Space Echo"], ["Delay", "Tape"]),
        (["Delay", "Spectral Delay"], ["Specialized", "Spectral"]),
        (["Distortion", "Distorted"], ["Distortion", "Distortion"]),
        (["Distortion", "Overdrive"], ["Distortion", "Overdrive"]),
        (["Distortion", "Tube Saturation"], ["Distortion", "Tube"]),
        (["Distortion", "Frequency Modulation"], ["Modulation", "FM"]),
        (["Dynamics", "Multi Band Compressor"], ["Dynamics", "Multi Band"]),
        (["Dynamics", "Limiter"], ["Dynamics", "Limiter"]),
        (["Dynamics", "Amplitude Modulation"], ["Modulation", "AM"]),
        (["Dynamics", "Tremolo"], ["Modulation", "Tremolo"]),
        (["Filter/EQ", "Bandpass Filter"], ["Filter", "Bandpass"]),
        (["Filter/EQ", "Highpass Filter"], ["Filter", "High-Pass"]),
        (["Filter/EQ", "Notch Filter"], ["Filter", "Notch"]),
        (["Filter/EQ", "Wah Wah"], ["Filter", "Wah-Wah"]),
        (["Gate/NR", "Gate"], ["Dynamics", "Gate"]),
        (["Pitch Shift", "Formant Shifter"], ["Multi-FX", "Special FX"]),
        (["Reverb", "Post Production Reverb"], ["Reverb", "Post-Production"]),
        (["Reverb", "Plates"], ["Reverb", "Plate"]),
        (["Reverb", "Spring Reverb"], ["Reverb", "Spring"]),
        (["Delay", "Single Tap Delay"], ["Delay", "Digital"]),
        (["Delay", "Multi Tap Delay"], ["Delay", "Multi-Tap"]),
        (["Filter/EQ", "Lowpass Filter"], ["Filter", "Low-Pass"]),
        (["Filter/EQ", "Auto Filter"], ["Filter", "Modulated"]),
        (["Filter/EQ", "Parametric EQ"], ["EQ", "Classic"]),
        (["Dynamics", "Single Band Compressor"], ["Dynamics", "Compressor"]),
        (["Dynamics", "Expander"], ["Dynamics", "Expander"]),
        (["Dynamics", "Transient Shaper"], ["Dynamics", "Transient Shaper"]),
        (["Reverb", "Rooms"], ["Reverb", "Room"]),
        (["Panning", "Stereo Enhancer"], ["Utilities", "Imaging"]),
        (["Panning", "Panning Rotator"], ["Utilities", "Imaging"]),
        (["Pitch Shift", "Frequency Shifter"], ["Modulation", "Frequency Shift"]),
        (["Phaser/Flanger", "Jet Flanger"], ["Modulation", "Flanger"]),
        (["Phaser/Flanger", "Discreet Flanger"], ["Modulation", "Flanger"]),
        (["Phaser/Flanger", "Multi Stage Phaser"], ["Modulation", "Phaser"]),
        (["Lo-Fi", "Bit Reduction"], ["Distortion", "Bit Crusher"]),
    ] {
        let mut m = ContentMetadata { legacy_attributes: attrs(labels), ..Default::default() };
        m.normalize_preset_tags(ContentKind::Effect);
        assert_eq!(m.types, [attrs(expected)], "{labels:?}");
    }
}

#[test]
fn mixed_legacy_analog_distortion_tags_resolve_to_distortion_subtype() {
    let mut m =
        ContentMetadata { legacy_attributes: attrs(["Distortion"]), types: vec![attrs(["Distortion", "Analog"])], ..Default::default() };
    m.normalize_preset_tags(ContentKind::Effect);
    assert_eq!(m.types, [attrs(["Distortion", "Distortion"])]);
}

#[test]
fn legacy_effect_families_resolve_independently() {
    for (labels, paths, expected) in [
        (
            vec!["Delay", "Spectral Delay", "Pitch Shift", "Granular Shifter"],
            vec![],
            vec![attrs(["Pitch", "Granular"]), attrs(["Specialized", "Spectral"])],
        ),
        (vec!["Enhancer"], vec![], vec![attrs(["Character", "Enhancer"])]),
        (vec!["Filter/EQ"], vec![attrs(["Filter/EQ", "EQ"])], vec![attrs(["EQ", "Classic"])]),
        (vec!["Filter/EQ", "Pitch Shift"], vec![], vec![attrs(["Multi-FX"]), attrs(["Pitch", "Pitch Shift"])]),
        (vec!["Filter/EQ", "Pitch Shift", "Notch Filter"], vec![], vec![attrs(["Filter", "Notch"]), attrs(["Pitch", "Pitch Shift"])]),
        (vec!["Delay", "Spectral Delay", "Space Echo"], vec![], vec![attrs(["Delay", "Tape"]), attrs(["Specialized", "Spectral"])]),
        (vec!["Reverb", "Overdrive"], vec![attrs(["Custom", "Detail"])], vec![attrs(["Custom", "Detail"]), attrs(["Reverb"])]),
    ] {
        let mut m = ContentMetadata {
            types: paths,
            characters: attrs(["Dry"]),
            legacy_attributes: labels.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        for _ in 0..2 {
            m.normalize_preset_tags(ContentKind::Effect);
            assert_eq!(m.types, expected, "{labels:?}");
            assert_eq!(m.characters, ["Dry"]);
        }
    }
}
