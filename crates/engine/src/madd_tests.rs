use super::Madd;

// 0.1 × 10 is 1.000000015 exactly, 1.0 once rounded: fused, the remainder survives.
#[test]
#[cfg(not(feature = "no-fma"))]
fn fused_by_default() {
    assert_eq!(0.1f32.madd(10.0, -1.0), 0.1f32.mul_add(10.0, -1.0));
    assert_ne!(0.1f32.madd(10.0, -1.0), 0.0);
    assert_eq!(0.1f64.madd(10.0, -1.0), 0.1f64.mul_add(10.0, -1.0));
}

#[test]
#[cfg(feature = "no-fma")]
fn a_multiply_then_an_add_without_fma() {
    assert_eq!(0.1f32.madd(10.0, -1.0), 0.0);
    assert_eq!(0.1f64.madd(10.0, -1.0), 0.1f64 * 10.0 - 1.0);
}
