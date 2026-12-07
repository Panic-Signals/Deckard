//! The Song view's rows: a Group's disclosure triangle opens it to a row per Sound, and
//! a closed Group's lane shows where its Sounds' audio is.

use super::*;
use crate::layout::{Act, apply_acts, header_rect};
use deckard_model::region::Region;

/// A region of a two-second file (a bar at the new project's 120 BPM) at `position`.
fn region(position: i64) -> Region {
    Region { position, path: "a.wav".into(), rate: 48_000, length: 96_000, start: 0, frames: 96_000 }
}

/// Two Groups; Group A's third Sound is named "Kick" and has a region a bar in.
fn two_groups() -> Harness<'static, App> {
    let mut h = blank_harness(true);
    apply_acts(h.state_mut(), vec![Act::AddGroup]);
    {
        let doc = h.state().doc.clone().unwrap();
        let mut d = doc.borrow_mut();
        let bar = d.project().bar_length();
        d.set_regions(0, 2, vec![region(bar)], "t").unwrap();
        d.rename(deckard_doc::Target::Sound(0, 2), "Kick").unwrap();
    }
    h.run_steps(3);
    assert_eq!(project_of(&h).groups.len(), 2);
    h
}

fn noted(h: &Harness<'static, App>, name: &str) -> Option<egui::Rect> {
    h.ctx.data(|d| d.get_temp(header_rect(name)))
}

/// Whether text `t` is drawn in `within`.
fn drawn(h: &Harness<'static, App>, t: &str, within: egui::Rect) -> bool {
    h.output().shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(x) if x.galley.text() == t && within.contains(x.pos)))
}

#[test]
fn the_triangle_opens_a_groups_sounds() {
    let mut h = two_groups();
    let a = noted(&h, "group row 0").expect("Group A's header");
    let b = noted(&h, "group row 1").expect("Group B's header");
    assert_eq!(b.top() - a.top(), 24.0, "closed, the Groups are a row apart");
    let triangle = noted(&h, "group disclosure 0").expect("Group A's triangle");
    assert!(a.contains(triangle.center()), "the triangle is on Group A's header");

    click(&mut h, triangle.center());
    assert!(h.state().group_open(0));
    // Sounds 1 to 4 are listed (the empty ones before Kick too, and one after it to drop
    // onto), 40 px each.
    let kick = noted(&h, "sound row 0 2").expect("Kick's header");
    assert_eq!(kick.top(), a.bottom() + 2.0 * 40.0);
    assert_eq!(kick.height(), 40.0);
    assert!(drawn(&h, "Kick", kick), "the Sound's name is drawn in its row");
    assert!(noted(&h, "sound row 0 3").is_some(), "a row for the empty Sound after Kick");
    assert!(noted(&h, "sound row 0 4").is_none(), "none for the ones after that");
    let moved = noted(&h, "group row 1").unwrap();
    assert_eq!(moved.top(), b.top() + 4.0 * 40.0, "Group B moved down under A's Sounds");

    let at = noted(&h, "group disclosure 0").unwrap().center();
    click(&mut h, at);
    assert!(!h.state().group_open(0));
    assert_eq!(noted(&h, "group row 1").unwrap().top(), b.top(), "closed again");
}

#[test]
fn a_closed_group_shows_where_its_audio_is() {
    let mut h = two_groups();
    let strips = |h: &Harness<'static, App>, g: usize| -> Vec<egui::Rect> {
        h.ctx.data(|d| d.get_temp(egui::Id::new(("deckard-song-strips", g)))).unwrap_or_default()
    };
    let lane = noted(&h, "group row 0").unwrap();
    let found = strips(&h, 0);
    assert_eq!(found.len(), 1, "one region, one strip");
    let s = found[0];
    assert_eq!(s.height(), 3.0);
    assert_eq!(s.bottom(), lane.bottom(), "along the bottom of the Group's lane");
    // The region is the song's second bar: as far from the song's start (the sections'
    // left) as it is long.
    let song_start = h.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("deckard-sections"))).unwrap().left();
    assert!(s.width() > 12.0, "a bar wide: {s:?}");
    assert!((s.left() - song_start - s.width()).abs() < 0.5, "{s:?} is the second bar, the song starting at {song_start}");
    let painted = h.output().shapes.iter().any(|x| matches!(&x.shape, egui::Shape::Rect(r) if r.rect == s && r.fill.a() > 0));
    assert!(painted, "the strip is drawn");
    assert!(strips(&h, 1).is_empty(), "Group B has no audio");

    // Open, the Sound's own row shows it instead.
    let at = noted(&h, "group disclosure 0").unwrap().center();
    click(&mut h, at);
    assert!(strips(&h, 0).is_empty());
}

/// The Song view with Group A open, to `$DECKARD_RENDER_DIR/song-rows.png` (run with
/// `--ignored`; needs a GPU).
#[test]
#[ignore]
fn render_song_rows() {
    let Some(dir) = render_dir() else { return };
    let mut h = two_groups();
    layout::style(&h.ctx);
    h.run_steps(2);
    h.render().unwrap().save(dir.join("song-rows-closed.png")).unwrap();
    let at = noted(&h, "group disclosure 0").unwrap().center();
    click(&mut h, at);
    h.run_steps(2);
    h.render().unwrap().save(dir.join("song-rows.png")).unwrap();
}
