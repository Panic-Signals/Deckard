use crate::repaint_log::Tally;
use eframe::egui;
use std::time::Duration;

fn cause(file: &'static str, line: u32) -> egui::RepaintCause {
    egui::RepaintCause { file, line, reason: "".into() }
}

#[test]
fn a_line_names_the_busiest_callers_first() {
    let mut t = Tally::default();
    for _ in 0..3 {
        t.pass(false, true, &[cause("a.rs", 1), cause("b.rs", 2)]);
    }
    t.pass(true, false, &[cause("b.rs", 2)]);
    t.input(&[egui::Event::PointerMoved(egui::pos2(1.0, 2.0)), egui::Event::PointerGone]);
    t.input(&[]);
    let line = t.line(Duration::from_secs(2));
    assert_eq!(
        line,
        "2 passes/s (4 in 2.00 s: 1 hidden, 3 after an immediate request, 1 with input: \
         PointerGone x1, PointerMoved x1); asked by b.rs:2 x4, a.rs:1 x3"
    );
}

#[test]
fn a_quiet_second_says_so() {
    let mut t = Tally::default();
    t.pass(false, false, &[]);
    assert_eq!(t.line(Duration::from_secs(1)), "1 passes/s (1 in 1.00 s: 0 hidden, 0 after an immediate request, 0 with input)");
}
