use crate::asio_retry::retry_delay;
use crate::{App, Mode, settings};
use deckard_engine::devices::{self, ASIO_BUILT, AudioDriver};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

#[test]
fn retry_delay_steps_up_and_caps_at_fifteen_seconds() {
    assert_eq!(retry_delay(0), Duration::from_secs(2));
    assert_eq!(retry_delay(1), Duration::from_secs(3));
    assert_eq!(retry_delay(2), Duration::from_secs(4));
    assert_eq!(retry_delay(3), Duration::from_secs(5));
    assert_eq!(retry_delay(4), Duration::from_secs(8));
    assert_eq!(retry_delay(5), Duration::from_secs(10));
    assert_eq!(retry_delay(6), Duration::from_secs(15));
    assert_eq!(retry_delay(50), Duration::from_secs(15));
}

#[test]
fn asio_retries_past_five_tries_and_never_gives_up() {
    if !ASIO_BUILT {
        return;
    }
    let probes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&probes);
    let mut app = App { settings: settings::Settings::default(), ..App::default() };
    app.settings.audio_driver = AudioDriver::Asio;
    app.settings.asio_device = Some("UMC ASIO Driver".into());
    app.asio.probe_hook = Some(Arc::new(move |name| {
        let n = counter.fetch_add(1, Ordering::Relaxed) + 1;
        Err(format!("ASIO driver \"{name}\" could not be opened: still waking ({n})"))
    }));
    devices::set_driver(AudioDriver::System);
    app.output = Some(Err("no output in tests".into()));
    app.output_fallback = Some("the driver isn't ready".into());

    // First call arms retry state without probing immediately.
    app.retry_asio();
    assert_eq!(app.asio.retry_tries(), Some(0));
    assert_eq!(probes.load(Ordering::Relaxed), 0);
    assert!(app.asio_next_repaint().is_some(), "schedules a repaint for the first retry");

    // Never probes while playing.
    app.playing = Some(Mode::Scene(0));
    app.asio.advance_retry_due();
    app.retry_asio();
    assert_eq!(probes.load(Ordering::Relaxed), 0);
    app.playing = None;

    // Retries well past the old 5-try limit without ever giving up.
    for n in 1..=8u32 {
        app.asio.advance_retry_due();
        app.retry_asio(); // starts probe (synchronous via test hook)
        app.retry_asio(); // collects result
        assert_eq!(app.asio.retry_tries(), Some(n));
        assert_eq!(probes.load(Ordering::Relaxed), n as usize);
        assert_eq!(devices::driver(), AudioDriver::System, "probing never flips active driver");
        assert!(app.output_fallback.as_deref().is_some_and(|m| m.contains(&format!("({n})"))));
    }

    // Wake / device-change resets backoff immediately to 0 (2s).
    app.asio.note_system_event(Instant::now());
    assert_eq!(app.asio.retry_tries(), Some(0));

    // Clock jump across OS sleep also resets backoff after it has climbed again.
    app.asio.advance_retry_due();
    app.retry_asio();
    app.retry_asio();
    assert_eq!(app.asio.retry_tries(), Some(1));
    app.asio.simulate_clock_jump(Duration::from_secs(30));
    app.retry_asio();
    assert_eq!(app.asio.retry_tries(), Some(0), "sleep clock jump resets backoff");

    // Closing or recovering clears retry state and repaint demand.
    app.output_fallback = None;
    app.retry_asio();
    assert_eq!(app.asio.retry_tries(), None);
    assert_eq!(app.asio_next_repaint(), None);
}

#[test]
fn burst_of_device_events_does_not_starve_imminent_retry() {
    if !ASIO_BUILT {
        return;
    }
    let probes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&probes);
    let mut app = App { settings: settings::Settings::default(), ..App::default() };
    app.settings.audio_driver = AudioDriver::Asio;
    app.settings.asio_device = Some("UMC ASIO Driver".into());
    app.asio.probe_hook = Some(Arc::new(move |_| {
        counter.fetch_add(1, Ordering::Relaxed);
        Err("not ready".into())
    }));
    app.output = Some(Err("no output in tests".into()));
    app.output_fallback = Some("not ready".into());

    app.retry_asio();
    assert_eq!(app.asio.retry_tries(), Some(0));
    app.asio.advance_retry_due();
    // Repeated device-change events while tries == 0 must not push `last` forward and starve the probe.
    app.asio.note_system_event(Instant::now());
    app.retry_asio();
    app.retry_asio();
    assert_eq!(probes.load(Ordering::Relaxed), 1, "imminent probe still runs despite event burst");
}
