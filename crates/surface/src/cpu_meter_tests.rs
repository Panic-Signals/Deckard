//! The CPU meter at the right end of the info bar: the audio thread's load, shown on
//! every page so it's plain when a project asks too much of the computer.

use crate::tests_support::view;
use crate::*;

fn eval<T: mlua::FromLuaMulti>(s: &Surface, v: &View, code: &str) -> T {
    s.with(v, None, |run| run.lua.load(code).eval::<T>()).unwrap().0.unwrap()
}

/// The info bar's right end, where the meter is.
fn meter(px: &[[u8; 4]]) -> Vec<[u8; 4]> {
    (35..59).flat_map(|y| (400..480).map(move |x| px[y * 960 + x])).collect()
}

#[test]
fn the_scripts_see_the_load() {
    let s = Surface::new();
    let mut v = view();
    v.cpu_load = Some(0.42);
    assert_eq!(eval::<Option<f64>>(&s, &v, "return deckard.state().cpu"), Some(0.42f32 as f64));
    v.cpu_load = None;
    assert_eq!(eval::<Option<f64>>(&s, &v, "return deckard.state().cpu"), None);
}

#[test]
fn the_info_bar_shows_the_load() {
    let mut v = view();
    v.cpu_load = Some(0.05);
    let (_, low) = Surface::new().screens(&v).unwrap();
    v.cpu_load = Some(0.95);
    let (_, high) = Surface::new().screens(&v).unwrap();
    assert_ne!(meter(&low), meter(&high), "a fuller meter at 95 %");
}

#[test]
fn the_load_reads_in_whole_percent() {
    let s = Surface::new();
    let v = view();
    let text = |l: f64| eval::<String>(&s, &v, &format!("return require('lib.widgets').cpu_text({l})"));
    assert_eq!(text(0.234), "23%");
    assert_eq!(text(1.0), "100%");
    assert_eq!(eval::<String>(&s, &v, "return require('lib.widgets').cpu_text(nil)"), "--");
}
