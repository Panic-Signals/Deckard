//! Change Instrument between the Sampler, the Sampler Preview and the Audio plug-in:
//! the sound's samples stay, in the instrument chosen.

use crate::{App, layout, loops};
use deckard_doc::{Chain, TakeSpec};

/// The instruments that hold samples.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Holder {
    Sampler,
    Preview,
    Audio,
}

impl App {
    /// Slot `i` of the chain shown is being changed to `what`. Where both are one of the
    /// Sampler, the Sampler Preview and the Audio plug-in, and there are samples to keep,
    /// the instrument is changed around them (one undo step) and this is `true`;
    /// otherwise nothing is done and the slot is replaced as any other is.
    pub(crate) fn change_keeping_samples(&mut self, i: usize, what: &layout::AddWhat) -> bool {
        let (Chain::Sound(g, s), 0) = (self.chain(), i) else { return false };
        let to = match what {
            layout::AddWhat::Sampler => Holder::Sampler,
            layout::AddWhat::NewSampler => Holder::Preview,
            layout::AddWhat::Audio => Holder::Audio,
            _ => return false,
        };
        let Some(doc) = self.doc.clone() else { return false };
        let Some(snd) = doc.borrow().project().groups.get(g).and_then(|x| x.sounds.get(s)).cloned() else { return false };
        let from = match (&snd.audio, &snd.sampler) {
            (Some(a), _) if snd.instrument == "AudioModule" && !a.takes.is_empty() => Holder::Audio,
            (_, Some(x)) if snd.instrument != "AudioModule" && !x.zones.is_empty() => {
                if snd.new_sampler.is_some() {
                    Holder::Preview
                } else {
                    Holder::Sampler
                }
            }
            _ => return false,
        };
        if from == to {
            return false;
        }
        // (The steps of a change by way of another instrument undo as one.)
        doc.borrow_mut().begin_take("Change Instrument");
        match (from, to) {
            (_, Holder::Audio) => self.sampler_to_audio(g, s, &snd),
            (Holder::Preview, _) => self.convert_instrument(false),
            (_, Holder::Preview) => self.convert_instrument(true),
            // An Audio plug-in's takes become a Sampler's zones by way of the Sampler Preview.
            _ => {
                self.convert_instrument(true);
                self.convert_instrument(false);
                self.status.clear();
            }
        }
        doc.borrow_mut().end_take();
        true
    }

    /// Sound (`g`, `s`)'s Sampler (`snd` as it is) made an Audio plug-in: each zone's
    /// sample a take, as long in beats as its tempo makes it (a Sampler Preview knows
    /// it) or, without one, as a loop loaded there would be.
    fn sampler_to_audio(&mut self, g: usize, s: usize, snd: &deckard_model::Sound) {
        let Some(doc) = self.doc.clone() else { return };
        let tempo = doc.borrow().project().tempo;
        let zones = snd.sampler.as_ref().map(|x| x.zones.as_slice()).unwrap_or_default();
        let mut takes = Vec::new();
        for z in zones {
            let (Some(file), Some(audio)) =
                (self.samples.path_of(&z.sample, self.path.as_deref()), self.samples.sample(&z.sample, self.path.as_deref()))
            else {
                self.status = format!("can't change it: {} is missing", z.sample.path);
                return;
            };
            let (frames, rate) = (audio.frames.len(), audio.rate);
            let play = (z.play_range.1 > z.play_range.0).then_some(z.play_range);
            let played = play.map_or(frames, |(lo, hi)| (hi - lo).max(1) as usize);
            let seconds = played as f64 / f64::from(rate.max(1));
            let name = file.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned());
            let beats = match z.meta.as_ref().and_then(|m| m.bpm).filter(|b| b.is_finite() && *b > 0.0) {
                Some(bpm) => seconds * bpm / 60.0,
                None => loops::beats(&name, played, rate, tempo),
            };
            takes.push((TakeSpec { file, frames, rate, beats }, play));
        }
        const SAMPLER_TUNE_SEMITONES: f64 = 36.0;
        let sound_tune = snd.sampler.as_ref().map_or(0.0, |x| x.tune * SAMPLER_TUNE_SEMITONES);
        let zone_tune = zones.first().map_or(0.0, |z| z.tune);
        let tune = (sound_tune + zone_tune).clamp(-SAMPLER_TUNE_SEMITONES, SAMPLER_TUNE_SEMITONES);
        if let Err(e) = doc.borrow_mut().sampler_to_audio(g, s, &takes, tune) {
            self.status = format!("can't change it: {e}");
        }
    }
}
