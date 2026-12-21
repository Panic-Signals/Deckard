//! A fixed-size, lock-free queue of samples from one producer thread to one consumer:
//! PipeWire's real-time thread puts, the capture's timer takes. Nothing allocates or
//! blocks after `new`. Samples move in whole frames.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

pub struct Ring {
    /// `f32` bits.
    buf: Box<[AtomicU32]>,
    channels: usize,
    /// Samples ever written and ever read; their difference is what waits.
    written: AtomicUsize,
    read: AtomicUsize,
}

impl Ring {
    /// Room for `capacity` samples (rounded down to whole frames of `channels`).
    pub fn new(capacity: usize, channels: usize) -> Self {
        let channels = channels.max(1);
        let capacity = (capacity / channels * channels).max(channels);
        Ring { buf: (0..capacity).map(|_| AtomicU32::new(0)).collect(), channels, written: AtomicUsize::new(0), read: AtomicUsize::new(0) }
    }

    /// The producer: put the whole frames of `data` that fit; the rest is dropped.
    /// Returns how many samples went in.
    pub fn push(&self, data: &[f32]) -> usize {
        let cap = self.buf.len();
        let w = self.written.load(Ordering::Relaxed);
        let r = self.read.load(Ordering::Acquire);
        let free = cap - w.wrapping_sub(r);
        let n = data.len().min(free) / self.channels * self.channels;
        for (i, v) in data[..n].iter().enumerate() {
            self.buf[(w.wrapping_add(i)) % cap].store(v.to_bits(), Ordering::Relaxed);
        }
        self.written.store(w.wrapping_add(n), Ordering::Release);
        n
    }

    /// The consumer: take as many whole frames as wait and fit in `out`. Returns how
    /// many samples were taken.
    pub fn pop(&self, out: &mut [f32]) -> usize {
        let cap = self.buf.len();
        let r = self.read.load(Ordering::Relaxed);
        let w = self.written.load(Ordering::Acquire);
        let n = w.wrapping_sub(r).min(out.len()) / self.channels * self.channels;
        for (i, o) in out[..n].iter_mut().enumerate() {
            *o = f32::from_bits(self.buf[(r.wrapping_add(i)) % cap].load(Ordering::Relaxed));
        }
        self.read.store(r.wrapping_add(n), Ordering::Release);
        n
    }
}
