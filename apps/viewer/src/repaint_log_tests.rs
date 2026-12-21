use crate::repaint_log::{SPIN_SECONDS, Spin, Tally, Watch, short};
use eframe::egui;
use std::time::Duration;

fn cause(file: &'static str, line: u32) -> egui::RepaintCause {
    egui::RepaintCause { file, line, reason: "".into() }
}

const SEC: Duration = Duration::from_secs(1);

/// A second of `passes` passes: `immediate` of them asked for at once, `input` with input.
fn second(passes: u32, immediate: u32, input: u32, callers: &[(&'static str, u32)]) -> Tally {
    let mut t = Tally::default();
    for i in 0..passes {
        let causes: Vec<_> = callers.iter().map(|&(f, l)| cause(f, l)).collect();
        t.pass(false, i < immediate, &causes);
        if i < input {
            t.input(&[egui::Event::PointerGone], false);
        }
    }
    t
}

const PACING: [(&str, u32); 2] = [("apps\\viewer\\src\\main.rs", 7059), ("apps\\viewer\\src\\jam_io.rs", 550)];
const SCROLL: (&str, u32) =
    ("C:\\Users\\me\\.cargo\\registry\\src\\index.crates.io-1949cf8c6b5b557f\\egui-0.36.2\\src\\containers\\scroll_area.rs", 1161);

#[test]
fn a_line_names_the_busiest_callers_first() {
    let mut t = Tally::default();
    for _ in 0..3 {
        t.pass(false, true, &[cause("a.rs", 1), cause("b.rs", 2)]);
    }
    t.pass(true, false, &[cause("b.rs", 2)]);
    t.input(&[egui::Event::PointerMoved(egui::pos2(1.0, 2.0)), egui::Event::PointerGone], true);
    t.input(&[], true);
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

#[test]
fn callers_are_named_short() {
    assert_eq!(short(SCROLL.0, SCROLL.1), "egui scroll_area.rs:1161");
    assert_eq!(short("apps\\viewer\\src\\layout\\browser.rs", 317), "layout\\browser.rs:317");
    assert_eq!(short("apps/viewer/src/main.rs", 9), "main.rs:9");
}

#[test]
fn a_spin_without_input_raises_the_alarm_naming_who_asks() {
    let mut w = Watch::default();
    // Paced at 60 a second: calm, and the pacing callers learnt.
    for _ in 0..5 {
        assert_eq!(w.second(&second(60, 0, 0, &PACING), SEC), Spin::None);
    }
    let spinning = [PACING[0], PACING[1], SCROLL];
    for s in 1..SPIN_SECONDS {
        assert_eq!(w.second(&second(480, 480, 0, &spinning), SEC), Spin::None, "second {s}");
    }
    let Spin::Started(text) = w.second(&second(480, 480, 0, &spinning), SEC) else { panic!("no alarm") };
    assert!(text.starts_with("The window is redrawing 480 times a second with no input, asked by egui scroll_area.rs:1161, "), "{text}");
    assert_eq!(w.alarm(), Some(text.as_str()));
    // It stays up through a calm second or two, and clears after SPIN_SECONDS of calm.
    for _ in 1..SPIN_SECONDS {
        assert_eq!(w.second(&second(60, 0, 0, &PACING), SEC), Spin::None);
        assert!(w.alarm().is_some());
    }
    assert_eq!(w.second(&second(60, 0, 0, &PACING), SEC), Spin::Ended(SPIN_SECONDS));
    assert_eq!(w.alarm(), None);
}

#[test]
fn hovering_and_scrolling_are_not_a_spin() {
    // As logged 2026-12-07 19:28:16-20: tooltips and scroll animations, with the mouse moving.
    let mut w = Watch::default();
    for (passes, immediate, input) in [(352, 288, 70), (231, 201, 47), (194, 182, 58), (255, 220, 66), (267, 210, 35), (156, 75, 38)] {
        assert_eq!(w.second(&second(passes, immediate, input, &[SCROLL]), SEC), Spin::None);
    }
    // Nor a short burst without input.
    for _ in 1..SPIN_SECONDS {
        assert_eq!(w.second(&second(400, 400, 0, &[SCROLL]), SEC), Spin::None);
    }
    assert_eq!(w.second(&second(60, 0, 0, &PACING), SEC), Spin::None);
    assert_eq!(w.alarm(), None);
}
