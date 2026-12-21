//! The format pod, byte for byte.
//!
//! The expected words are derived by hand from the SPA layout as of PipeWire 0.3.48
//! (spa/pod/pod.h, spa/utils/type.h, spa/param/format.h, spa/param/audio/raw.h): no C
//! compiler with the PipeWire headers is at hand where these tests are written. A pod
//! is an 8-byte header {body size u32, type u32}; a body is padded to 8 bytes; an
//! object's body is {object type u32, id u32} then properties {key u32, flags u32,
//! value pod}. If capture fails to negotiate on a real system, check these first.

use crate::pipewire_pod::audio_format_f32;

fn words(bytes: &[u8]) -> Vec<u32> {
    assert_eq!(bytes.len() % 4, 0);
    bytes.as_chunks::<4>().0.iter().map(|w| u32::from_ne_bytes(*w)).collect()
}

#[test]
fn the_format_pod_matches_pipewire_s_layout() {
    #[rustfmt::skip]
    let expected: [u32; 42] = [
        0x0000_00A0, // object header: body size 160
        0x0000_000F, //   type SPA_TYPE_Object (15)
        0x0004_0003, // object body: type SPA_TYPE_OBJECT_Format (0x40003)
        0x0000_0003, //   id SPA_PARAM_EnumFormat (3)
        0x0000_0001, // prop key SPA_FORMAT_mediaType (1)
        0x0000_0000, //   flags
        0x0000_0004, //   value header: size 4
        0x0000_0003, //     type SPA_TYPE_Id (3)
        0x0000_0001, //   SPA_MEDIA_TYPE_audio (1)
        0x0000_0000, //   padding to 8
        0x0000_0002, // prop key SPA_FORMAT_mediaSubtype (2)
        0x0000_0000, //   flags
        0x0000_0004, //   value header: size 4
        0x0000_0003, //     type SPA_TYPE_Id
        0x0000_0001, //   SPA_MEDIA_SUBTYPE_raw (1)
        0x0000_0000, //   padding
        0x0001_0001, // prop key SPA_FORMAT_AUDIO_format (0x10001)
        0x0000_0000, //   flags
        0x0000_0004, //   value header: size 4
        0x0000_0003, //     type SPA_TYPE_Id
        0x0000_011B, //   SPA_AUDIO_FORMAT_F32_LE (0x11B)
        0x0000_0000, //   padding
        0x0001_0003, // prop key SPA_FORMAT_AUDIO_rate (0x10003)
        0x0000_0000, //   flags
        0x0000_0004, //   value header: size 4
        0x0000_0004, //     type SPA_TYPE_Int (4)
        0x0000_BB80, //   48000
        0x0000_0000, //   padding
        0x0001_0004, // prop key SPA_FORMAT_AUDIO_channels (0x10004)
        0x0000_0000, //   flags
        0x0000_0004, //   value header: size 4
        0x0000_0004, //     type SPA_TYPE_Int
        0x0000_0002, //   2
        0x0000_0000, //   padding
        0x0001_0005, // prop key SPA_FORMAT_AUDIO_position (0x10005)
        0x0000_0000, //   flags
        0x0000_0010, //   value header: size 16 (child header 8 + 2 × 4)
        0x0000_000D, //     type SPA_TYPE_Array (13)
        0x0000_0004, //   array child header: size 4
        0x0000_0003, //     type SPA_TYPE_Id
        0x0000_0003, //   SPA_AUDIO_CHANNEL_FL (3)
        0x0000_0004, //   SPA_AUDIO_CHANNEL_FR (4); 16 bytes, so no padding
    ];
    assert_eq!(words(&audio_format_f32(48_000, 2)), expected);
}

#[test]
fn mono_is_one_mono_position_padded_to_eight() {
    let w = words(&audio_format_f32(44_100, 1));
    // 4 + 5 × 6 words, then the position prop: key, flags, header (size 12), child
    // header, MONO, padding.
    assert_eq!(w.len(), 4 + 30 + 8);
    assert_eq!(w[0] as usize, (w.len() - 2) * 4);
    assert_eq!(w[26], 44_100);
    assert_eq!(w[32], 1);
    assert_eq!(&w[34..], &[0x10005, 0, 12, 13, 4, 3, 2, 0]);
}

#[test]
fn more_channels_leave_the_positions_to_pipewire() {
    let w = words(&audio_format_f32(48_000, 6));
    assert_eq!(w.len(), 4 + 30);
    assert_eq!(w[0], 0x80);
    assert_eq!(w[32], 6);
}
