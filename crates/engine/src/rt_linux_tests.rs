//! Linux only: the audio threads asked for real-time scheduling.

/// The calling thread's policy and priority as reported by the kernel.
fn scheduling() -> (i32, i32) {
    // Read the kernel state directly because pthread_getschedparam can cache it.
    // SAFETY: a pid of zero selects the calling thread.
    let policy = unsafe { libc::sched_getscheduler(0) };
    assert!(policy >= 0, "could not read thread scheduling policy: {}", std::io::Error::last_os_error());

    let mut param = libc::sched_param { sched_priority: 0 };
    // SAFETY: param is valid for the call, and a pid of zero selects the calling thread.
    let result = unsafe { libc::sched_getparam(0, &mut param) };
    assert_eq!(result, 0, "could not read thread scheduling priority: {}", std::io::Error::last_os_error());
    (policy, param.sched_priority)
}

/// Granted, the thread is SCHED_FIFO at [`super::PRIORITY`]; refused (no CAP_SYS_NICE or
/// RLIMIT_RTPRIO), it is left as it was. (The Docker build runs with SYS_NICE, so there
/// the granted path is the one tested.)
#[test]
fn promoting_asks_for_fifo_and_is_left_alone_when_refused() {
    let (before, granted, after) = std::thread::spawn(|| {
        let before = scheduling();
        let granted = super::try_promote();
        (before, granted, scheduling())
    })
    .join()
    .unwrap();
    if granted {
        assert_eq!(after, (libc::SCHED_FIFO, super::PRIORITY));
    } else {
        assert_eq!(after, before);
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
