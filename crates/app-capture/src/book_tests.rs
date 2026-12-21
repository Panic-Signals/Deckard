use crate::book::AppBook;
use crate::{AppId, AppInfo};
use std::time::{Duration, Instant};

fn t(s: u64) -> Instant {
    use std::sync::OnceLock;
    static BASE: OnceLock<Instant> = OnceLock::new();
    *BASE.get_or_init(Instant::now) + Duration::from_secs(s)
}

fn entry(pid: u32, id: &str, name: &str) -> (u32, AppId, String) {
    (pid, AppId(id.into()), name.into())
}

#[test]
fn same_name_from_several_processes_is_one_entry() {
    let mut b = AppBook::new(4242);
    b.saw(
        &[
            (100, AppId("com.google.Chrome".into()), "Google Chrome".into()),
            (101, AppId("com.google.Chrome".into()), "Google Chrome".into()),
        ],
        t(0),
    );
    assert_eq!(b.list(t(0)), vec![AppInfo { id: AppId("com.google.Chrome".into()), name: "Google Chrome".into(), live: true }]);
}

#[test]
fn deckard_itself_is_never_listed() {
    let mut b = AppBook::new(4242);
    b.saw(&[entry(4242, "deckard", "DECKARD")], t(0));
    assert!(b.list(t(0)).is_empty());
}

#[test]
fn an_app_seen_earlier_stays_listed_after_its_stream_goes() {
    let mut b = AppBook::new(1);
    let spotify = AppId("spotify".into());
    b.saw(&[entry(7, "spotify", "Spotify")], t(0));
    assert!(b.is_live(&spotify));
    assert!(b.list(t(0))[0].live);
    b.saw(&[], t(600));
    assert_eq!(b.list(t(600)).len(), 1);
    assert!(!b.is_live(&spotify));
    assert!(!b.list(t(600))[0].live, "listed, but not playing");
}

#[test]
fn an_app_present_but_not_playing_is_listed_as_not_live() {
    let mut b = AppBook::new(4242);
    b.saw(&[entry(7, "spotify", "Spotify")], t(0));
    b.saw_idle(&[entry(8, "music", "Music"), entry(4242, "deckard", "DECKARD")], t(0));
    let got: Vec<(String, bool)> = b.list(t(0)).into_iter().map(|a| (a.name, a.live)).collect();
    assert_eq!(got, [("Music".to_string(), false), ("Spotify".to_string(), true)]);
    // Seeing it idle doesn't make a playing app stop counting as live.
    b.saw_idle(&[entry(9, "spotify", "Spotify")], t(0));
    assert!(b.is_live(&AppId("spotify".into())));
}

#[test]
fn sorted_by_name_case_insensitively() {
    let mut b = AppBook::new(1);
    b.saw(&[entry(2, "spotify", "spotify"), entry(3, "firefox", "Firefox"), entry(4, "music", "apple music")], t(0));
    let names: Vec<String> = b.list(t(0)).into_iter().map(|a| a.name).collect();
    assert_eq!(names, ["apple music", "Firefox", "spotify"]);
}

#[test]
fn apps_with_the_same_name_are_ordered_by_id() {
    let mut b = AppBook::new(1);
    let ids: Vec<String> = (0..20).map(|i| format!("app.{i:02}")).collect();
    let seen: Vec<(u32, AppId, String)> = ids.iter().rev().enumerate().map(|(pid, id)| entry(pid as u32 + 2, id, "Same")).collect();
    b.saw(&seen, t(0));
    let got: Vec<String> = b.list(t(0)).into_iter().map(|a| a.id.0).collect();
    assert_eq!(got, ids);
}
