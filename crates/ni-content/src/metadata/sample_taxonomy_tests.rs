use super::*;

fn metadata(types: &[&[&str]], characters: &[&str]) -> ContentMetadata {
    ContentMetadata {
        types: types.iter().map(|path| path.iter().map(|&s| s.to_owned()).collect()).collect(),
        characters: characters.iter().map(|&s| s.to_owned()).collect(),
        ..Default::default()
    }
}

#[test]
fn legacy_drum_paths_separate_timbre_from_articulation() {
    let mut m = metadata(&[&["Drums", "Snare", "Analog"], &["Drums", "Snare", "Rimshot"]], &["Analog"]);
    m.normalize_factory_sample_tags(ContentKind::OneShot);
    assert_eq!(m.types, [["Drums", "Snare"], ["Drums", "Snare Rimshot"]]);
    assert_eq!(m.characters, ["Analog"]);
}

#[test]
fn loop_prefix_is_removed_and_plays_no_part_in_modern_facets() {
    let mut m = metadata(&[&["Loops", "Percussion", "Various"], &["Loops", "Shaker"]], &["Sequence/Loop", "Sequenced / Looped"]);
    m.normalize_factory_sample_tags(ContentKind::Loop);
    assert_eq!(m.types, [["Percussion", "Other"], ["Percussion", "Shaker"]]);
    assert_eq!(m.characters, ["Sequenced / Looped"]);
}

#[test]
fn kit_and_project_genres_use_the_browser_taxonomy() {
    let mut kit = metadata(&[&["Kits", "Urban Kit"]], &[]);
    kit.normalize_factory_sample_tags(ContentKind::Group);
    assert_eq!(kit.types, [["Kits", "Hip Hop"]]);
    let mut project = metadata(&[&["Urban"]], &[]);
    project.normalize_factory_sample_tags(ContentKind::Project);
    assert_eq!(project.types, [["Hip Hop"]]);
}

#[test]
fn other_subtypes_and_unrelated_kinds_keep_their_tags() {
    let mut m = metadata(&[&["Producer", "Kit", "Digital"], &["Drums", "Sampler", "Unlisted"]], &["Vinyl"]);
    let expected = m.clone();
    m.normalize_factory_sample_tags(ContentKind::OneShot);
    assert_eq!(m, expected);
    let mut m = metadata(&[&["Loops", "Synth"]], &["Sequence/Loop"]);
    let expected = m.clone();
    m.normalize_factory_sample_tags(ContentKind::Sound);
    assert_eq!(m, expected);
}

#[test]
fn unqualified_factory_sample_attributes_can_add_a_second_parent() {
    let mut m = metadata(&[&["Drums", "Clap"]], &[]);
    m.legacy_attributes = vec!["Clap".into(), "Drums".into()];
    m.normalize_factory_sample_tags(ContentKind::OneShot);
    assert_eq!(m.types, [["Drums", "Clap"], ["Percussion", "Clap"]]);
    let mut modern = metadata(&[&["Drums", "Clap"]], &[]);
    modern.normalize_factory_sample_tags(ContentKind::OneShot);
    assert_eq!(modern.types, [["Drums", "Clap"]]);
}

#[test]
fn legacy_sample_kind_only_uses_paths_with_distinctive_legacy_structure() {
    assert_eq!(metadata(&[&["Drums", "Hihat Closed"]], &[]).legacy_sample_kind(), Some(ContentKind::OneShot));
    assert_eq!(metadata(&[&["Drums", "Percussion"]], &[]).legacy_sample_kind(), Some(ContentKind::OneShot));
    assert_eq!(metadata(&[&["Drums", "Hi-Hat Closed"]], &[]).legacy_sample_kind(), None);
    assert_eq!(metadata(&[&["Drums", "Kick"]], &[]).legacy_sample_kind(), None);
    assert_eq!(metadata(&[&["Loops"], &["Bass"]], &[]).legacy_sample_kind(), Some(ContentKind::Loop));
    assert_eq!(metadata(&[&["Loops"], &["Drums", "Hihat Closed"]], &[]).legacy_sample_kind(), None);
}
