use super::Quiet;

const RATE: f64 = 48_000.0;

fn blocks(q: &Quiet, n: usize, input: f32, output: f32) {
    let (i, o) = ([input; 480], [output; 480]);
    for _ in 0..n {
        q.heard((&i, &i), (&o, &o));
    }
}

#[test]
fn sound_in_and_none_out_for_five_seconds_is_silent() {
    let q = Quiet::default();
    blocks(&q, 499, 0.25, 0.0);
    assert_eq!(q.silent_for(RATE), None);
    blocks(&q, 1, 0.25, 0.0);
    assert_eq!(q.silent_for(RATE), Some(240_000));
    blocks(&q, 1, 0.25, 0.1);
    assert_eq!(q.silent_for(RATE), None, "it sounds again");
}

#[test]
fn nothing_in_and_nothing_out_is_only_a_rest() {
    let q = Quiet::default();
    blocks(&q, 5_000, 0.0, 0.0);
    assert_eq!(q.silent_for(RATE), None);
}
