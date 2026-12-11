use super::*;

fn tuner() -> Shared {
    let class = &crate::tuner::CLASS;
    let id = crate::PluginId::parse(&class.plugin_id(), class.name).unwrap();
    Plugin::native(class, id, class.name, 48_000.0).shared()
}

#[test]
fn acquires_a_reader_lock_released_before_the_deadline() {
    let plugin = tuner();
    let mut reading = Some(plugin.peek_wait());
    let result = plugin.try_briefly(|_| {
        drop(reading.take().expect("the next attempt should acquire the released lock"));
        Duration::from_micros(199)
    });
    assert!(result.is_ok());
    assert!(reading.is_none(), "expected contention before acquiring the lock");
}

#[test]
fn returns_would_block_at_the_deadline() {
    let plugin = tuner();
    let _reading = plugin.peek_wait();
    let mut elapsed = [Duration::from_micros(199), Duration::from_micros(200)].into_iter();
    let result = plugin.try_briefly(|_| elapsed.next().expect("retried past the deadline"));
    assert!(matches!(result, Err(TryLockError::WouldBlock)));
    assert_eq!(elapsed.len(), 0, "gave up before the deadline");
}

#[test]
#[ignore = "scheduler-dependent contention measurement"]
fn measure_audio_acquisitions_under_brief_contention() {
    let plugin = tuner();
    let (rounds, mut got) = (200, 0);
    for _ in 0..rounds {
        let held = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            s.spawn(|| {
                let reading = plugin.peek_wait();
                held.wait();
                let started = Instant::now();
                while started.elapsed() < Duration::from_micros(20) {
                    std::hint::spin_loop();
                }
                drop(reading);
            });
            held.wait();
            got += usize::from(plugin.try_audio().is_ok());
        });
    }
    let percent = 100.0 * got as f64 / rounds as f64;
    println!("Audio lock acquisition rate: {percent:.1}% ({got}/{rounds})");
}
