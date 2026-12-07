//! The sample queue between PipeWire's real-time thread and the capture's timer.

use crate::ring::Ring;
use std::sync::Arc;

#[test]
fn what_goes_in_comes_out_in_order() {
    let r = Ring::new(8, 2);
    assert_eq!(r.push(&[1.0, 2.0, 3.0, 4.0]), 4);
    let mut out = [0.0; 8];
    assert_eq!(r.pop(&mut out), 4);
    assert_eq!(&out[..4], &[1.0, 2.0, 3.0, 4.0]);
    assert_eq!(r.pop(&mut out), 0);
}

#[test]
fn a_full_ring_drops_the_newest_whole_frames() {
    let r = Ring::new(6, 2);
    assert_eq!(r.push(&[1.0, 2.0, 3.0, 4.0]), 4);
    // Room for 2 samples: one frame of the three goes in.
    assert_eq!(r.push(&[5.0, 6.0, 7.0, 8.0, 9.0, 10.0]), 2);
    let mut out = [0.0; 6];
    assert_eq!(r.pop(&mut out), 6);
    assert_eq!(out, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
}

#[test]
fn pop_takes_whole_frames_that_fit() {
    let r = Ring::new(8, 2);
    r.push(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    let mut out = [0.0; 3];
    assert_eq!(r.pop(&mut out), 2);
    assert_eq!(&out[..2], &[1.0, 2.0]);
    let mut out = [0.0; 8];
    assert_eq!(r.pop(&mut out), 4);
    assert_eq!(&out[..4], &[3.0, 4.0, 5.0, 6.0]);
}

#[test]
fn it_wraps_around() {
    let r = Ring::new(4, 1);
    let mut out = [0.0; 4];
    for round in 0..10 {
        let v = round as f32;
        assert_eq!(r.push(&[v, v + 0.5, v + 0.25]), 3);
        assert_eq!(r.pop(&mut out), 3);
        assert_eq!(&out[..3], &[v, v + 0.5, v + 0.25]);
    }
}

#[test]
fn two_threads_see_every_sample_once() {
    let r = Arc::new(Ring::new(64, 1));
    let producer = {
        let r = r.clone();
        std::thread::spawn(move || {
            let mut next = 0u32;
            while next < 10_000 {
                let chunk: Vec<f32> = (next..(next + 7).min(10_000)).map(|v| v as f32).collect();
                next += r.push(&chunk) as u32;
            }
        })
    };
    let mut seen = 0u32;
    let mut out = [0.0; 16];
    while seen < 10_000 {
        let n = r.pop(&mut out);
        for v in &out[..n] {
            assert_eq!(*v, seen as f32);
            seen += 1;
        }
    }
    producer.join().unwrap();
}
