//! Turns a stream that goes quiet when nothing plays into one that never stops: the
//! gap is filled with silence at the stream's rate, so a recording keeps its timing.

use crate::{DataFn, Format};
use std::time::{Duration, Instant};

const GAP: Duration = Duration::from_millis(20);
/// Frames of silence per sink call (the buffer is made once).
const CHUNK_FRAMES: usize = 4096;

pub struct Pump {
    format: Format,
    sink: DataFn,
    start: Instant,
    last_push: Instant,
    delivered: u64,
    silence: Vec<f32>,
}

impl Pump {
    pub fn new(format: Format, sink: DataFn, start: Instant) -> Self {
        Pump { format, sink, start, last_push: start, delivered: 0, silence: vec![0.0; CHUNK_FRAMES * format.channels.max(1)] }
    }

    pub fn push(&mut self, data: &[f32], now: Instant) {
        self.last_push = now;
        self.delivered += (data.len() / self.format.channels.max(1)) as u64;
        (self.sink)(data);
    }

    /// Call regularly: after 20 ms without audio, fill what is missing with silence.
    pub fn tick(&mut self, now: Instant) {
        if now.saturating_duration_since(self.last_push) < GAP {
            return;
        }
        let elapsed = now.saturating_duration_since(self.start);
        let due = (elapsed.as_nanos() * self.format.rate as u128 / 1_000_000_000) as u64;
        let ch = self.format.channels.max(1);
        let mut short = due.saturating_sub(self.delivered);
        while short > 0 {
            let n = short.min(CHUNK_FRAMES as u64) as usize;
            (self.sink)(&self.silence[..n * ch]);
            self.delivered += n as u64;
            short -= n as u64;
        }
    }
}
