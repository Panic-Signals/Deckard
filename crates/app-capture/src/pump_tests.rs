use crate::Format;
use crate::pump::Pump;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FMT: Format = Format { rate: 48_000, channels: 2 };

fn pump(start: Instant) -> (Pump, Arc<Mutex<Vec<f32>>>) {
    let got = Arc::new(Mutex::new(Vec::new()));
    let sink = got.clone();
    let p = Pump::new(FMT, Box::new(move |d: &[f32]| sink.lock().unwrap().extend_from_slice(d)), start);
    (p, got)
}

fn ms(t: Instant, n: u64) -> Instant {
    t + Duration::from_millis(n)
}

#[test]
fn audio_passes_through() {
    let t = Instant::now();
    let (mut p, got) = pump(t);
    let data: Vec<f32> = (0..512).map(|i| i as f32 / 512.0).collect();
    p.push(&data, t);
    assert_eq!(*got.lock().unwrap(), data);
}

#[test]
fn silence_fills_a_gap_at_the_stream_rate() {
    let t = Instant::now();
    let (mut p, got) = pump(t);
    p.tick(ms(t, 100));
    let got = got.lock().unwrap();
    assert_eq!(got.len(), 4_800 * 2);
    assert!(got.iter().all(|&s| s == 0.0));
}

#[test]
fn no_silence_while_audio_keeps_coming() {
    let t = Instant::now();
    let (mut p, got) = pump(t);
    p.push(&vec![0.5; 480 * 2], t);
    p.tick(ms(t, 5));
    assert_eq!(got.lock().unwrap().len(), 480 * 2);
}

#[test]
fn a_gap_after_audio_fills_only_the_missing_time() {
    let t = Instant::now();
    let (mut p, got) = pump(t);
    p.push(&vec![0.5; 4_800 * 2], t);
    p.tick(ms(t, 300));
    let got = got.lock().unwrap();
    assert_eq!(got.len(), (4_800 + 9_600) * 2);
    assert!(got[4_800 * 2..].iter().all(|&s| s == 0.0));
}

#[test]
fn buffers_longer_than_the_gap_do_not_get_silence_between_them() {
    // 1_024-frame buffers (21.3 ms at 48 kHz), the first arriving a little after the
    // start as a device's would, with the 10 ms timer ticking in between.
    let t = Instant::now();
    let (mut p, got) = pump(t);
    let at = |k: u64| t + Duration::from_micros(5_000 + k * 21_300);
    let mut tick = 0;
    for k in 0..10 {
        p.push(&vec![0.5; 1_024 * 2], at(k));
        while ms(t, tick) < at(k + 1) {
            if ms(t, tick) > at(k) {
                p.tick(ms(t, tick));
            }
            tick += 10;
        }
    }
    let got = got.lock().unwrap();
    assert_eq!(got.len(), 10 * 1_024 * 2);
    assert!(got.iter().all(|&s| s == 0.5));
}

#[test]
fn a_long_sleep_fills_at_most_a_second_and_moves_on() {
    // Windows' clock counts a suspend: an hour later, a second of silence, not an hour.
    let t = Instant::now();
    let (mut p, got) = pump(t);
    p.tick(t + Duration::from_secs(3_600));
    assert_eq!(got.lock().unwrap().len(), 48_000 * 2);
    // The timing goes on from there: 100 ms later, 100 ms more.
    p.tick(t + Duration::from_secs(3_600) + Duration::from_millis(100));
    assert_eq!(got.lock().unwrap().len(), (48_000 + 4_800) * 2);
}
