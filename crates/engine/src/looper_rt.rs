//! Loopers at play (docs/superpowers/specs/2026-12-01-looper-design.md): each hears its
//! sound's own audio input, the song playing or not. Whether that input is also heard
//! is the Looper's Monitor: the engine doesn't pass it through the sound itself.

use super::{JOB_FRAMES, SampleCache};
use deckard_model::{AudioSource, Project, Sound};
use deckard_plugins::{Shared, Slot};
use std::collections::VecDeque;

/// A Looper at play: its instance, the interface channels of its sound's input, and
/// the sound's input gain.
pub(crate) struct LooperRt {
    pub plugin: Shared,
    pub channels: (usize, usize),
    pub gain: f32,
}

/// Whether sound `snd` is played by a Looper.
pub(crate) fn is_looper(snd: &Sound) -> bool {
    snd.plugin.as_ref().is_some_and(|p| deckard_plugins::looper::is_looper(&p.id))
}

/// `project`'s Loopers that have an input to hear, with the instances `cache` has.
pub(crate) fn loopers_of(project: &Project, cache: &SampleCache) -> Vec<LooperRt> {
    let mut out = Vec::new();
    for (g, grp) in project.groups.iter().enumerate() {
        for (s, snd) in grp.sounds.iter().enumerate().filter(|(_, snd)| is_looper(snd)) {
            let (Some(pr), AudioSource::Ext(n)) = (&snd.plugin, snd.channel.audio_in) else { continue };
            let (Some(plugin), Some(channels)) =
                (cache.loaded_plugin(Slot::Sound { group: g, sound: s }, &pr.id, &pr.name), super::ext_channels(n))
            else {
                continue;
            };
            out.push(LooperRt { plugin, channels, gain: deckard_model::level_gain(snd.channel.input_gain) as f32 });
        }
    }
    out
}

/// Each Looper hears the first `frames` frames of `q`, at its sound's input gain. No
/// allocating. (A Looper the screens hold at that moment misses the block.)
pub(crate) fn hear(loopers: &[LooperRt], scratch: &mut (Vec<f32>, Vec<f32>), q: &VecDeque<[f32; 32]>, frames: usize) {
    let n = q.len().min(frames).min(JOB_FRAMES).min(scratch.0.len()).min(scratch.1.len());
    for z in loopers {
        let Ok(mut p) = z.plugin.try_lock() else { continue };
        for (f, frame) in q.iter().take(n).enumerate() {
            (scratch.0[f], scratch.1[f]) = (frame[z.channels.0] * z.gain, frame[z.channels.1] * z.gain);
        }
        p.input(&scratch.0[..n], &scratch.1[..n]);
    }
}
