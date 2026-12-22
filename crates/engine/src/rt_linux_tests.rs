//! Linux only: the audio threads asked for real-time scheduling.

/// The calling thread's policy and priority.
fn scheduling() -> (i32, i32) {
    let mut policy = 0;
    let mut param = libc::sched_param { sched_priority: 0 };
    // SAFETY: both point at valid places, for the calling thread.
    unsafe { libc::pthread_getschedparam(libc::pthread_self(), &mut policy, &mut param) };
    (policy, param.sched_priority)
}

/// Granted, the thread is SCHED_FIFO at [`super::PRIORITY`]; refused (no CAP_SYS_NICE or
/// RLIMIT_RTPRIO), it is left as it was. (The Docker build runs with SYS_NICE, so there
/// the granted path is the one tested.)
#[test]
fn promoting_asks_for_fifo_and_is_left_alone_when_refused() {
    let (granted, got) = std::thread::spawn(|| (super::try_promote(), scheduling())).join().unwrap();
    if granted {
        assert_eq!(got, (libc::SCHED_FIFO, super::PRIORITY));
    } else {
        assert_eq!(got.0, libc::SCHED_OTHER);
    }
}

#[test]
fn promote_is_try_promote() {
    let got = std::thread::spawn(|| {
        super::promote(128, 48_000);
        scheduling()
    })
    .join()
    .unwrap();
    let expected = std::thread::spawn(|| (super::try_promote(), scheduling()).1).join().unwrap();
    assert_eq!(got, expected);
}
