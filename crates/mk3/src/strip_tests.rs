use super::*;

fn strip_report(finger1: u16, finger2: u16) -> Vec<u8> {
    let mut r = vec![0u8; 42];
    r[0] = 1;
    r[30..32].copy_from_slice(&finger1.to_le_bytes());
    r[32..34].copy_from_slice(&finger2.to_le_bytes());
    r
}

/// The MK3 touch strip reports 1..=1024 (0x0001..=0x0400) across its length and 0 when
/// untouched; 1024 at the right/top end must stay touched at pos = 1.0, not wrap to 0
/// (finger released).
#[test]
fn strip_top_end_1024_stays_touched_at_one() {
    let mut d = Decoder::new();
    let mut ev = Vec::new();
    // Baseline report (untouched).
    d.decode(&strip_report(0, 0), &mut ev);
    assert!(ev.is_empty());

    // Far left edge (1) -> Touch down at 0.0.
    d.decode(&strip_report(1, 0), &mut ev);
    assert_eq!(ev, [Event::Touch(0, 0, 0.0)]);
    ev.clear();

    // Near top end (1019) -> move.
    d.decode(&strip_report(1019, 0), &mut ev);
    assert_eq!(ev, [Event::Touch(0, 1, 1018.0 / 1023.0)]);
    ev.clear();

    // Top end (1024 / 0x0400) -> move to 1.0, NOT a release.
    d.decode(&strip_report(1024, 0), &mut ev);
    assert_eq!(ev, [Event::Touch(0, 1, 1.0)]);
    ev.clear();

    // Holding steady at 1024 emits nothing.
    d.decode(&strip_report(1024, 0), &mut ev);
    assert!(ev.is_empty());

    // Finger lifted (0) -> release at 1.0.
    d.decode(&strip_report(0, 0), &mut ev);
    assert_eq!(ev, [Event::Touch(0, 2, 1.0)]);
}
