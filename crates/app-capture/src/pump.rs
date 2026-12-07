//! Turns a stream that goes quiet when nothing plays into one that never stops: the
//! gap is filled with silence at the stream's rate, so a recording keeps its timing.

use crate::{DataFn, Format};
use std::time::{Duration, Instant};

/// The shortest wait before silence; longer when the buffers are (twice the last one).
const MIN_GAP: Duration = Duration::from_millis(20);
/// Frames of silence per sink call (the buffer is made once).
const CHUNK_FRAMES: usize = 4096;

pub struct Pump {
    format: Format,
    sink: DataFn,
    start: Instant,
    last_push: Instant,
    /// How long without audio counts as a gap.
    gap: Duration,
    delivered: u64,
    silence: Vec<f32>,
}

impl Pump {
    pub fn new(format: Format, sink: DataFn, start: Instant) -> Self {
        Pump {
            format,
            sink,
            start,
            last_push: start,
            gap: MIN_GAP,
            delivered: 0,
            silence: vec![0.0; CHUNK_FRAMES * format.channels.max(1)],
        }
    }

    pub fn push(&mut self, data: &[f32], now: Instant) {
        let frames = (data.len() / self.format.channels.max(1)) as u64;
        let lasts = Duration::from_nanos(frames * 1_000_000_000 / u64::from(self.format.rate.max(1)));
        self.gap = MIN_GAP.max(lasts * 2);
        self.last_push = now;
        self.delivered += frames;
        (self.sink)(data);
    }

    /// Call regularly: after 20 ms without audio (or twice the last buffer's length, if
    /// that is longer), fill what is missing with silence (a second of it at most).
    pub fn tick(&mut self, now: Instant) {
        if now.saturating_duration_since(self.last_push) < self.gap {
            return;
        }
        let elapsed = now.saturating_duration_since(self.start);
        let due = (elapsed.as_nanos() * self.format.rate as u128 / 1_000_000_000) as u64;
        let ch = self.format.channels.max(1);
        // After a long sleep (Windows' clock counts a suspend), a second at most: the
        // timing goes on from now.
        let most = u64::from(self.format.rate.max(1));
        if due.saturating_sub(self.delivered) > most {
            self.delivered = due - most;
        }
        let mut short = due.saturating_sub(self.delivered);
        while short > 0 {
            let n = short.min(CHUNK_FRAMES as u64) as usize;
            (self.sink)(&self.silence[..n * ch]);
            self.delivered += n as u64;
            short -= n as u64;
        }
    }
}
