//! The format a PipeWire capture stream asks for, as a SPA pod built by hand (the
//! headers' `spa_pod_builder` is inline C). Nothing here calls PipeWire, so it is built
//! (and tested) on every OS. Pods are in the host's byte order.
//!
//! The values are PipeWire 0.3.48's (spa/utils/type.h, spa/param/param.h,
//! spa/param/format.h, spa/param/audio/raw.h); they are part of the wire protocol and
//! haven't changed since.

const TYPE_ID: u32 = 3;
const TYPE_INT: u32 = 4;
const TYPE_ARRAY: u32 = 13;
const TYPE_OBJECT: u32 = 15;
const TYPE_OBJECT_FORMAT: u32 = 0x4_0003;
const PARAM_ENUM_FORMAT: u32 = 3;
const FORMAT_MEDIA_TYPE: u32 = 1;
const FORMAT_MEDIA_SUBTYPE: u32 = 2;
const FORMAT_AUDIO_FORMAT: u32 = 0x1_0001;
const FORMAT_AUDIO_RATE: u32 = 0x1_0003;
const FORMAT_AUDIO_CHANNELS: u32 = 0x1_0004;
const FORMAT_AUDIO_POSITION: u32 = 0x1_0005;
const MEDIA_TYPE_AUDIO: u32 = 1;
const MEDIA_SUBTYPE_RAW: u32 = 1;
const AUDIO_FORMAT_F32_LE: u32 = 0x11B;
const CHANNEL_MONO: u32 = 2;
const CHANNEL_FL: u32 = 3;
const CHANNEL_FR: u32 = 4;

/// The `SPA_TYPE_OBJECT_Format` / `SPA_PARAM_EnumFormat` object for interleaved
/// `f32` (`SPA_AUDIO_FORMAT_F32_LE`) at `rate` Hz with `channels` channels. Mono and
/// stereo name their channel positions; for more, PipeWire picks the default layout.
pub fn audio_format_f32(rate: u32, channels: u32) -> Vec<u8> {
    let mut body = Vec::with_capacity(160);
    put(&mut body, &[TYPE_OBJECT_FORMAT, PARAM_ENUM_FORMAT]);
    prop(&mut body, FORMAT_MEDIA_TYPE, TYPE_ID, MEDIA_TYPE_AUDIO);
    prop(&mut body, FORMAT_MEDIA_SUBTYPE, TYPE_ID, MEDIA_SUBTYPE_RAW);
    prop(&mut body, FORMAT_AUDIO_FORMAT, TYPE_ID, AUDIO_FORMAT_F32_LE);
    prop(&mut body, FORMAT_AUDIO_RATE, TYPE_INT, rate);
    prop(&mut body, FORMAT_AUDIO_CHANNELS, TYPE_INT, channels);
    let positions: &[u32] = match channels {
        1 => &[CHANNEL_MONO],
        2 => &[CHANNEL_FL, CHANNEL_FR],
        _ => &[],
    };
    if !positions.is_empty() {
        // An array pod: its header, then the child pod's header {size 4, Id}, then the
        // values, padded to 8.
        put(&mut body, &[FORMAT_AUDIO_POSITION, 0, 8 + 4 * positions.len() as u32, TYPE_ARRAY, 4, TYPE_ID]);
        put(&mut body, positions);
        pad(&mut body);
    }
    let mut pod = Vec::with_capacity(body.len() + 8);
    put(&mut pod, &[body.len() as u32, TYPE_OBJECT]);
    pod.extend_from_slice(&body);
    pod
}

fn put(out: &mut Vec<u8>, words: &[u32]) {
    for w in words {
        out.extend_from_slice(&w.to_ne_bytes());
    }
}

fn pad(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(8) {
        out.push(0);
    }
}

/// A property {key, flags 0} whose value is a 4-byte pod of `ty`, padded to 8.
fn prop(out: &mut Vec<u8>, key: u32, ty: u32, value: u32) {
    put(out, &[key, 0, 4, ty, value]);
    pad(out);
}
