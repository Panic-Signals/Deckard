use crate::{AudioSource, MidiDest, Sound};

/// A sound that takes an audio input is set up, as one that plays MIDI out is: its pad
/// is lit and its row coloured.
#[test]
fn an_audio_input_puts_a_sound_in_use() {
    assert!(!Sound::default().in_use(), "an empty sound");
    let mut s = Sound::default();
    s.channel.audio_in = AudioSource::Ext(2);
    assert!(s.in_use());
    let mut s = Sound::default();
    s.channel.midi_out = MidiDest::Port("Moog".into());
    assert!(s.in_use());
    assert!(Sound { name: "Kick".into(), ..Sound::default() }.in_use());
    assert!(Sound { instrument: "Sampler".into(), ..Sound::default() }.in_use());
}
