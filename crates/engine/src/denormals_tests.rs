use std::hint::black_box;

#[test]
#[cfg(target_arch = "x86_64")]
fn after_flush_to_zero_denormals_are_zero_in_and_out() {
    std::thread::spawn(|| {
        let tiny = f32::MIN_POSITIVE;
        assert_ne!(black_box(tiny) * black_box(0.5), 0.0, "before: a denormal result");
        super::flush_to_zero();
        assert_eq!(black_box(tiny) * black_box(0.5), 0.0, "a result too small to be normal is zero");
        let denormal = f32::from_bits(1);
        assert_eq!(black_box(denormal) * black_box(1.0), 0.0, "a denormal operand reads as zero");
        assert_eq!(black_box(1.5f32) * black_box(2.0), 3.0, "normal numbers are untouched");
    })
    .join()
    .unwrap();
}

#[test]
#[cfg(target_arch = "x86_64")]
fn an_audio_thread_flushes_denormals() {
    // The output callback's thread and the render workers are raised through this.
    std::thread::spawn(|| {
        crate::pool::promote_current(256, 48_000);
        assert_eq!(black_box(f32::MIN_POSITIVE) * black_box(0.5), 0.0);
    })
    .join()
    .unwrap();
}
