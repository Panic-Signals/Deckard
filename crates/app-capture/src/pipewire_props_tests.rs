//! Which PipeWire nodes count as apps, which is plain logic and runs anywhere.

use crate::AppId;
use crate::pipewire_props::{is_app_output, is_audio_sink, node_app};

fn props(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

const DECKARD: u32 = 4242;

#[test]
fn output_streams_are_apps_and_deckard_is_not() {
    let firefox = props(&[("media.class", "Stream/Output/Audio"), ("application.name", "Firefox"), ("application.process.id", "77")]);
    assert_eq!(node_app(&firefox, DECKARD), Some((77, AppId("Firefox".into()), "Firefox".into())));

    let own = props(&[("media.class", "Stream/Output/Audio"), ("application.name", "deckard"), ("application.process.id", "4242")]);
    assert_eq!(node_app(&own, DECKARD), None);

    let sink = props(&[("media.class", "Audio/Sink"), ("application.name", "Firefox"), ("application.process.id", "77")]);
    assert_eq!(node_app(&sink, DECKARD), None);
}

#[test]
fn capture_streams_are_not_apps() {
    let rec = props(&[("media.class", "Stream/Input/Audio"), ("application.name", "OBS"), ("application.process.id", "5")]);
    assert_eq!(node_app(&rec, DECKARD), None);
}

#[test]
fn without_a_name_the_binary_names_the_app_and_without_either_it_is_skipped() {
    let bin = props(&[("media.class", "Stream/Output/Audio"), ("application.process.binary", "mpv"), ("application.process.id", "9")]);
    assert_eq!(node_app(&bin, DECKARD), Some((9, AppId("mpv".into()), "mpv".into())));
    let blank = props(&[("media.class", "Stream/Output/Audio"), ("application.name", "  "), ("application.process.binary", "mpv")]);
    assert_eq!(node_app(&blank, DECKARD).map(|a| a.1), Some(AppId("mpv".into())));
    let none = props(&[("media.class", "Stream/Output/Audio"), ("application.process.id", "9")]);
    assert_eq!(node_app(&none, DECKARD), None);
}

#[test]
fn an_unknown_process_id_is_zero_and_kept() {
    let p = props(&[("media.class", "Stream/Output/Audio"), ("application.name", "spotify")]);
    assert_eq!(node_app(&p, DECKARD), Some((0, AppId("spotify".into()), "spotify".into())));
    let bad = props(&[("media.class", "Stream/Output/Audio"), ("application.name", "spotify"), ("application.process.id", "x")]);
    assert_eq!(node_app(&bad, DECKARD).map(|a| a.0), Some(0));
}

#[test]
fn only_output_streams_are_worth_a_closer_look() {
    assert!(is_app_output(&props(&[("media.class", "Stream/Output/Audio")])));
    assert!(!is_app_output(&props(&[("media.class", "Audio/Sink")])));
    assert!(!is_app_output(&props(&[("node.name", "x")])));
}

#[test]
fn a_sink_means_pipewire_handles_audio() {
    assert!(is_audio_sink(&props(&[("media.class", "Audio/Sink")])));
    // A card on the Pro Audio profile is one duplex node.
    assert!(is_audio_sink(&props(&[("media.class", "Audio/Duplex")])));
    assert!(!is_audio_sink(&props(&[("media.class", "Stream/Output/Audio")])));
    assert!(!is_audio_sink(&props(&[])));
}
