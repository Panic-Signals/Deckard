//! Linux: what the engine's audio threads ask of the scheduler (`pool::rt`).

/// SCHED_FIFO priority of the audio threads: under the IRQ threads of the sound card,
/// which `rtirq` raises to the 80s and 90s on the Maschine+.
pub const PRIORITY: i32 = 70;

/// SCHED_FIFO for the calling thread, for the rest of its life, when the process may
/// (CAP_SYS_NICE, or RLIMIT_RTPRIO, which the Maschine+ image's service sets); otherwise
/// it stays as it is. It doesn't allocate, so the audio thread can call it.
pub fn promote(_frames: u32, _rate: u32) {
    try_promote();
}

/// [`promote`], saying whether the scheduler agreed.
pub fn try_promote() -> bool {
    let param = libc::sched_param { sched_priority: PRIORITY };
    // SAFETY: `param` is valid for the call, which only changes the calling thread.
    unsafe { libc::pthread_setschedparam(libc::pthread_self(), libc::SCHED_FIFO, &param) == 0 }
}
pub fn audio_workgroup() -> usize {
    0
}
pub fn release(_wg: usize) {}
pub fn join(_wg: usize) -> Option<()> {
    None
}
pub fn workgroup_parallelism() -> Option<usize> {
    None
}
pub fn physical_cores() -> Option<usize> {
    None
}

#[cfg(test)]
#[path = "rt_linux_tests.rs"]
mod tests;
