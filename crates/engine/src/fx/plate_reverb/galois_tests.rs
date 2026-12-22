use super::*;

/// The feedback matrix as Maschine sums it: each row in turn, its terms in column order.
fn by_rows(m: &[f32], x: &[f32; W]) -> [f32; W] {
    let mut y = [0.0f32; W];
    for r in 0..W {
        let mut acc = 0.0f32;
        for j in 0..W {
            acc = m[r + W * j].madd(x[j], acc);
        }
        y[r] = acc + 0.0;
    }
    y
}

#[test]
fn the_feedback_matrix_sums_as_maschine_does_bit_for_bit() {
    let mut seed = 0x9e37_79b9u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32 - 0.5
    };
    for _ in 0..200 {
        let m: Vec<f32> = (0..W * W).map(|_| next()).collect();
        let x: [f32; W] = std::array::from_fn(|_| next() * 3.0);
        let want = by_rows(&m, &x);
        let got = feedback(&m, &x);
        assert_eq!(got.map(f32::to_bits), want.map(f32::to_bits));
    }
}
