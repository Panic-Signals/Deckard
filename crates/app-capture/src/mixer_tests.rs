use crate::mixer::Mixer;
use std::time::{Duration, Instant};

fn flush(m: &mut Mixer, now: Instant) -> Vec<Vec<f32>> {
    let mut out = Vec::new();
    m.flush(now, &mut |d| out.push(d.to_vec()));
    out
}

#[test]
fn two_sources_are_summed() {
    let t = Instant::now();
    let mut m = Mixer::new(2);
    m.add(1);
    m.add(2);
    m.push(1, &[0.25; 4], t);
    m.push(2, &[0.5; 4], t);
    assert_eq!(flush(&mut m, t), vec![vec![0.75; 4]]);
}

#[test]
fn a_source_that_stops_does_not_stall_the_others() {
    let t = Instant::now();
    let mut m = Mixer::new(2);
    m.add(1);
    m.add(2);
    for _ in 0..3 {
        m.push(1, &[0.25; 4], t);
    }
    m.push(2, &[0.5; 4], t);
    let mut got = flush(&mut m, t);
    m.remove(2);
    got.extend(flush(&mut m, t));
    let total: usize = got.iter().map(Vec::len).sum();
    assert_eq!(total, 3 * 4);
    assert_eq!(got[0], vec![0.75; 4]);
    assert!(got[1..].iter().flatten().all(|&s| s == 0.25));
}

#[test]
fn output_waits_for_all_live_sources_up_to_the_latency_limit() {
    let t = Instant::now();
    let mut m = Mixer::new(2);
    m.add(1);
    m.add(2);
    m.push(1, &[0.25; 4], t);
    assert!(flush(&mut m, t + Duration::from_millis(10)).is_empty());
    assert_eq!(flush(&mut m, t + Duration::from_millis(21)), vec![vec![0.25; 4]]);
}
