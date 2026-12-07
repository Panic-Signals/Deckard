//! Sums several sources' streams into one, frame for frame.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

const LATENCY: Duration = Duration::from_millis(20);
const SCRATCH_SAMPLES: usize = 1 << 15;

struct Source {
    key: u32,
    buf: VecDeque<f32>,
    /// When its data began to wait.
    since: Option<Instant>,
}

pub struct Mixer {
    channels: usize,
    sources: Vec<Source>,
    scratch: Vec<f32>,
}

impl Mixer {
    pub fn new(channels: usize) -> Self {
        Mixer { channels: channels.max(1), sources: Vec::new(), scratch: Vec::with_capacity(SCRATCH_SAMPLES) }
    }

    pub fn add(&mut self, key: u32) {
        if self.sources.iter().all(|s| s.key != key) {
            self.sources.push(Source { key, buf: VecDeque::with_capacity(SCRATCH_SAMPLES), since: None });
        }
    }

    /// The source's unmixed rest is dropped.
    pub fn remove(&mut self, key: u32) {
        self.sources.retain(|s| s.key != key);
    }

    pub fn push(&mut self, key: u32, data: &[f32], now: Instant) {
        if let Some(s) = self.sources.iter_mut().find(|s| s.key == key) {
            if s.buf.is_empty() {
                s.since = Some(now);
            }
            s.buf.extend(data.iter().copied());
        }
    }

    /// Emit what every live source has; once data has waited 20 ms for a slow source,
    /// emit it with that source as silence.
    pub fn flush(&mut self, now: Instant, out: &mut dyn FnMut(&[f32])) {
        let ch = self.channels;
        let frames = |s: &Source| s.buf.len() / ch;
        let all = self.sources.iter().map(frames).min().unwrap_or(0);
        if all > 0 {
            self.mix(all, now, out);
        }
        let waited = self.sources.iter().filter_map(|s| s.since).min().is_some_and(|t| now.saturating_duration_since(t) >= LATENCY);
        if waited {
            let most = self.sources.iter().map(frames).max().unwrap_or(0);
            if most > 0 {
                self.mix(most, now, out);
            }
        }
    }

    /// Mix `frames` frames from every source (a short one counts as silence past its end).
    fn mix(&mut self, frames: usize, now: Instant, out: &mut dyn FnMut(&[f32])) {
        let n = frames * self.channels;
        self.scratch.clear();
        self.scratch.resize(n, 0.0);
        for s in &mut self.sources {
            let take = n.min(s.buf.len());
            for (acc, v) in self.scratch.iter_mut().zip(s.buf.drain(..take)) {
                *acc += v;
            }
            s.since = if s.buf.is_empty() { None } else { Some(now) };
        }
        out(&self.scratch);
    }
}
