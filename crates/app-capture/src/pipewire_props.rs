//! The Linux backend's plain logic: which PipeWire nodes are apps playing audio, and
//! what they are called. Nothing here calls PipeWire, so it is built (and tested) on
//! every OS.

use crate::AppId;

/// The media class of an application's playback stream.
pub const APP_OUTPUT: &str = "Stream/Output/Audio";

/// A node's app: (process ID, or 0 when unknown; id; name to show).
pub type NodeApp = (u32, AppId, String);

pub fn prop<'a>(props: &'a [(String, String)], key: &str) -> Option<&'a str> {
    props.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// Is the node an application's playback stream? (What a registry global says is enough
/// to tell; its process ID needs the node's full properties.)
pub fn is_app_output(props: &[(String, String)]) -> bool {
    prop(props, "media.class") == Some(APP_OUTPUT)
}

/// The app behind a node, from its full properties: only playback streams, and none of
/// DECKARD's own (`application.process.id` == `deckard_pid`). The id and name are
/// `application.name`, else `application.process.binary`; a node with neither is
/// skipped.
pub fn node_app(props: &[(String, String)], deckard_pid: u32) -> Option<NodeApp> {
    if !is_app_output(props) {
        return None;
    }
    let pid = prop(props, "application.process.id").and_then(|p| p.trim().parse::<u32>().ok()).unwrap_or(0);
    if pid != 0 && pid == deckard_pid {
        return None;
    }
    let named = |key| prop(props, key).map(str::trim).filter(|n| !n.is_empty());
    let name = named("application.name").or_else(|| named("application.process.binary"))?;
    Some((pid, AppId(name.to_string()), name.to_string()))
}

/// Is the node an audio output device (a sink, or a duplex node: a card on the Pro
/// Audio profile)? With none, PipeWire isn't the sound server here (PulseAudio or bare
/// ALSA is), and no app's audio goes through it.
pub fn is_audio_sink(props: &[(String, String)]) -> bool {
    matches!(prop(props, "media.class"), Some("Audio/Sink" | "Audio/Duplex"))
}
