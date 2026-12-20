//! Settings ▸ WI-FI on the controller (the Maschine+): the networks around, and joining
//! one, a password typed on the naming page's keyboard for a secured one.

use std::time::Instant;

use deckard_mk3::Event;

use crate::tests_support::view;
use crate::*;

fn press(s: &mut Surface, v: &View, name: &'static str) -> Vec<Action> {
    let now = Instant::now();
    let mut out = s.event(&Event::Button(name, true), v, now);
    out.extend(s.event(&Event::Button(name, false), v, now));
    out
}

fn turn(s: &mut Surface, v: &View, steps: i32) -> Vec<Action> {
    s.event(&Event::Wheel(steps), v, Instant::now())
}

fn shows(s: &Surface, v: &View, want: &str) -> bool {
    s.screen_text(v).iter().any(|t| t == want)
}

fn net(ssid: &str, secure: bool, saved: bool, in_use: bool) -> WifiNetwork {
    WifiNetwork { ssid: ssid.into(), signal: 60, secure, in_use, saved }
}

/// A Maschine+ with three networks around, Home the one it's on.
fn wifi_view() -> View {
    let mut v = view();
    v.wifi = WifiView {
        available: true,
        busy: false,
        networks: vec![net("Home", true, true, true), net("Cafe", false, false, false), net("Studio", true, false, false)],
        status: "Connected to Home".into(),
        ..Default::default()
    };
    v
}

/// SETTINGS, then the WI-FI tab: the second row's first (WHEEL_DOWN from GENERAL).
fn on_wifi_tab(s: &mut Surface, v: &View) -> Vec<Action> {
    press(s, v, "BUTTON_SETTINGS");
    assert_eq!(s.page(), "settings");
    press(s, v, "BUTTON_WHEEL_DOWN")
}

#[test]
fn settings_has_a_second_row_of_tabs_with_wifi() {
    let (mut s, v) = (Surface::new(), wifi_view());
    press(&mut s, &v, "BUTTON_SETTINGS");
    for tab in ["GENERAL", "AUDIO", "MIDI", "HARDWARE", "WI-FI"] {
        assert!(shows(&s, &v, tab), "{tab}: {:?}", s.screen_text(&v));
    }
}

#[test]
fn opening_the_wifi_tab_lists_the_networks_and_search_searches() {
    let (mut s, v) = (Surface::new(), wifi_view());
    // (Looking, not searching: a search lets the Wi-Fi move to another access point of the
    // network, and a router can give it another address there.)
    assert_eq!(on_wifi_tab(&mut s, &v), [Action::WifiLook]);
    for t in ["Home", "Cafe", "Studio", "Connected to Home", "SEARCH", "DISCONNECT"] {
        assert!(shows(&s, &v, t), "{t}: {:?}", s.screen_text(&v));
    }
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_7"), [Action::WifiScan], "SEARCH again");
}

#[test]
fn the_network_its_on_is_left_with_the_same_button() {
    let (mut s, mut v) = (Surface::new(), wifi_view());
    on_wifi_tab(&mut s, &v);
    assert!(shows(&s, &v, "DISCONNECT") && !shows(&s, &v, "CONNECT"), "{:?}", s.screen_text(&v));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::WifiDisconnect]);
    v.wifi.networks[0].in_use = false;
    assert!(shows(&s, &v, "CONNECT") && !shows(&s, &v, "DISCONNECT"));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::WifiConnect], "and back");
}

#[test]
fn an_open_network_connects_at_once() {
    let (mut s, v) = (Surface::new(), wifi_view());
    on_wifi_tab(&mut s, &v);
    turn(&mut s, &v, 1);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::WifiConnect]);
    assert_eq!(s.take_wifi(), Some(("Cafe".into(), None)));
}

#[test]
fn a_secured_network_asks_for_its_password() {
    let (mut s, v) = (Surface::new(), wifi_view());
    on_wifi_tab(&mut s, &v);
    turn(&mut s, &v, 2);
    assert!(press(&mut s, &v, "BUTTON_WHEEL").is_empty(), "the password first");
    assert_eq!(s.page(), "name");
    assert!(shows(&s, &v, "PASSWORD FOR STUDIO"), "{:?}", s.screen_text(&v));
    // A password's own symbols: the fifth row.
    for _ in 0..4 {
        press(&mut s, &v, "BUTTON_WHEEL_DOWN");
    }
    press(&mut s, &v, "BUTTON_WHEEL");
    press(&mut s, &v, "BUTTON_WHEEL_UP");
    press(&mut s, &v, "BUTTON_WHEEL_UP");
    press(&mut s, &v, "BUTTON_WHEEL_UP");
    for _ in 0..7 {
        press(&mut s, &v, "BUTTON_WHEEL");
    }
    assert!(shows(&s, &v, "$aaaaaaa"), "{:?}", s.screen_text(&v));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::WifiConnect]);
    assert_eq!(s.take_wifi(), Some(("Studio".into(), Some("$aaaaaaa".into()))));
    assert_eq!(s.page(), "settings", "back to the list, to see it connect");
    assert!(shows(&s, &v, "Studio"), "{:?}", s.screen_text(&v));
}

#[test]
fn a_password_shorter_than_eight_isnt_sent() {
    let (mut s, v) = (Surface::new(), wifi_view());
    on_wifi_tab(&mut s, &v);
    turn(&mut s, &v, 2);
    press(&mut s, &v, "BUTTON_SCREEN_8");
    press(&mut s, &v, "BUTTON_WHEEL");
    assert!(press(&mut s, &v, "BUTTON_SCREEN_8").is_empty());
    assert_eq!(s.page(), "name");
    press(&mut s, &v, "BUTTON_SCREEN_7");
    assert_eq!(s.page(), "settings", "CANCEL: back to the list");
}

#[test]
fn a_saved_network_connects_without_the_password() {
    let (mut s, mut v) = (Surface::new(), wifi_view());
    v.wifi.networks[0].in_use = false;
    on_wifi_tab(&mut s, &v);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::WifiConnect]);
    assert_eq!(s.take_wifi(), Some(("Home".into(), None)));
}

#[test]
fn where_deckard_doesnt_set_wifi_the_tab_says_so() {
    let (mut s, v) = (Surface::new(), view());
    assert!(on_wifi_tab(&mut s, &v).is_empty(), "no search");
    assert!(press(&mut s, &v, "BUTTON_SCREEN_8").is_empty());
    assert!(shows(&s, &v, "Wi-Fi is set on the Maschine+"), "{:?}", s.screen_text(&v));
}

#[test]
fn hotspot_asks_before_it_leaves_the_network_its_on() {
    let (mut s, v) = (Surface::new(), wifi_view());
    on_wifi_tab(&mut s, &v);
    assert!(press(&mut s, &v, "BUTTON_SCREEN_4").is_empty(), "asked first");
    for t in ["Disconnect from Home?", "CANCEL", "START"] {
        assert!(shows(&s, &v, t), "{t}: {:?}", s.screen_text(&v));
    }
    assert!(press(&mut s, &v, "BUTTON_WHEEL").is_empty(), "the hidden list isn't chosen from");
    assert!(press(&mut s, &v, "BUTTON_SCREEN_7").is_empty(), "CANCEL");
    assert!(shows(&s, &v, "Cafe") && !shows(&s, &v, "START"));
    press(&mut s, &v, "BUTTON_SCREEN_4");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::WifiHotspot(true)]);
    assert!(!shows(&s, &v, "START"), "answered");
    // Another tab drops the question.
    press(&mut s, &v, "BUTTON_SCREEN_4");
    press(&mut s, &v, "BUTTON_WHEEL_UP");
    press(&mut s, &v, "BUTTON_WHEEL_DOWN");
    assert!(!shows(&s, &v, "START"));
}

#[test]
fn hotspot_turns_on_and_shows_how_to_join() {
    let (mut s, mut v) = (Surface::new(), wifi_view());
    v.wifi.networks[0].in_use = false;
    on_wifi_tab(&mut s, &v);
    assert!(shows(&s, &v, "HOTSPOT"), "{:?}", s.screen_text(&v));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_4"), [Action::WifiHotspot(true)]);
    v.wifi.hotspot = true;
    v.wifi.hotspot_name = "DECKARD Plus".into();
    v.wifi.hotspot_password = "k3epITs4fe".into();
    v.wifi.status = "Hotspot on (10.42.0.1)".into();
    for t in ["DECKARD Plus", "k3epITs4fe", "Hotspot on (10.42.0.1)"] {
        assert!(shows(&s, &v, t), "{t}: {:?}", s.screen_text(&v));
    }
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_4"), [Action::WifiHotspot(false)], "and off");
}

#[test]
fn no_hotspot_where_deckard_doesnt_set_wifi() {
    let (mut s, v) = (Surface::new(), view());
    on_wifi_tab(&mut s, &v);
    assert!(!shows(&s, &v, "HOTSPOT"));
    assert!(press(&mut s, &v, "BUTTON_SCREEN_4").is_empty());
}

#[test]
fn ssh_turns_on_with_a_made_up_password_that_can_be_changed() {
    let (mut s, mut v) = (Surface::new(), wifi_view());
    v.wifi.ssh_available = true;
    on_wifi_tab(&mut s, &v);
    assert!(shows(&s, &v, "SSH"), "{:?}", s.screen_text(&v));
    assert!(press(&mut s, &v, "BUTTON_SCREEN_2").is_empty(), "the password first");
    assert_eq!(s.page(), "name");
    assert!(shows(&s, &v, "ROOT PASSWORD"), "{:?}", s.screen_text(&v));
    let made =
        s.screen_text(&v).into_iter().find(|t| t.len() == 10 && t.chars().all(|c| c.is_ascii_alphanumeric())).expect("a made-up password");
    // One more character, typed.
    press(&mut s, &v, "BUTTON_WHEEL");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::Ssh(true)]);
    assert_eq!(s.take_ssh_password(), Some(format!("{made}A")));
    assert_eq!(s.page(), "settings");
}

#[test]
fn with_ssh_on_the_display_says_how_to_log_in() {
    let (mut s, mut v) = (Surface::new(), wifi_view());
    v.wifi.ssh_available = true;
    v.wifi.ssh = true;
    v.wifi.ssh_password = "Moog-1234".into();
    v.wifi.address = "192.168.1.186".into();
    on_wifi_tab(&mut s, &v);
    for t in ["ssh root@192.168.1.186", "Moog-1234"] {
        assert!(shows(&s, &v, t), "{t}: {:?}", s.screen_text(&v));
    }
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_2"), [Action::Ssh(false)], "and off");
}

#[test]
fn no_ssh_where_it_cant_be_set() {
    let (mut s, v) = (Surface::new(), wifi_view());
    on_wifi_tab(&mut s, &v);
    assert!(!shows(&s, &v, "SSH"));
    assert!(press(&mut s, &v, "BUTTON_SCREEN_2").is_empty());
}

#[test]
fn the_file_server_turns_on_and_says_where_to_go() {
    let (mut s, mut v) = (Surface::new(), wifi_view());
    v.wifi.files_available = true;
    v.wifi.files_password = "Moog-1234".into();
    v.wifi.address = "192.168.1.186".into();
    on_wifi_tab(&mut s, &v);
    assert!(shows(&s, &v, "FILES"), "{:?}", s.screen_text(&v));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_3"), [Action::Files(true)]);
    v.wifi.files = true;
    v.wifi.files_port = 80;
    assert!(shows(&s, &v, "http://192.168.1.186"), "{:?}", s.screen_text(&v));
    assert!(shows(&s, &v, "Moog-1234"), "{:?}", s.screen_text(&v));
    v.wifi.files_port = 8080;
    assert!(shows(&s, &v, "http://192.168.1.186:8080"), "{:?}", s.screen_text(&v));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_3"), [Action::Files(false)], "and off");
}

/// The desktops paired for sync are named; SHIFT + HOTSPOT forgets them (every display
/// button on the tab is taken: SHIFT changes what they do, and say).
#[test]
fn the_paired_desktops_are_named_and_shift_hotspot_unpairs_them() {
    let (mut s, mut v) = (Surface::new(), wifi_view());
    v.wifi.files_available = true;
    on_wifi_tab(&mut s, &v);
    assert!(!shows(&s, &v, "PAIRED"), "none paired: {:?}", s.screen_text(&v));
    v.wifi.paired = vec!["Studio Mac".into(), "Laptop".into()];
    assert!(shows(&s, &v, "PAIRED"), "{:?}", s.screen_text(&v));
    assert!(shows(&s, &v, "Studio Mac, Laptop"), "{:?}", s.screen_text(&v));
    s.event(&Event::Button("BUTTON_SHIFT", true), &v, Instant::now());
    assert!(shows(&s, &v, "UNPAIR"), "{:?}", s.screen_text(&v));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_4"), [Action::SyncForget], "not HOTSPOT");
    s.event(&Event::Button("BUTTON_SHIFT", false), &v, Instant::now());
}

#[test]
fn no_file_server_where_there_is_none() {
    let (mut s, v) = (Surface::new(), wifi_view());
    on_wifi_tab(&mut s, &v);
    assert!(!shows(&s, &v, "FILES"));
    assert!(press(&mut s, &v, "BUTTON_SCREEN_3").is_empty());
}

/// The WI-FI tab and its password entry to `DECKARD_RENDER_DIR` (`--ignored`; to look at).
#[test]
#[ignore]
fn render_wifi() {
    let Ok(dir) = std::env::var("DECKARD_RENDER_DIR").map(std::path::PathBuf::from) else { return };
    let write = |px: &[[u8; 4]], name: &str| {
        let f = std::fs::File::create(dir.join(name)).unwrap();
        let mut e = png::Encoder::new(f, 960, 272);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(&px.concat()).unwrap();
    };
    let (mut s, mut v) = (Surface::new(), wifi_view());
    for (i, n) in ["Neighbour 2.4", "Office Guest", "BTHub-55X", "Printer"].iter().enumerate() {
        v.wifi.networks.push(WifiNetwork { ssid: (*n).into(), signal: 80 - i as u8 * 18, secure: i != 3, in_use: false, saved: false });
    }
    press(&mut s, &v, "BUTTON_SETTINGS");
    write(&s.picture(&v), "settings-general.png");
    let mut hw = v.clone();
    hw.settings.values.insert("theme".into(), "Palenight".into());
    for _ in 0..3 {
        press(&mut s, &hw, "BUTTON_SCREEN_6");
    }
    write(&s.picture(&hw), "settings-hardware.png");
    for _ in 0..3 {
        press(&mut s, &hw, "BUTTON_SCREEN_5");
    }
    press(&mut s, &v, "BUTTON_WHEEL_DOWN");
    turn(&mut s, &v, 2);
    write(&s.picture(&v), "settings-wifi.png");
    press(&mut s, &v, "BUTTON_WHEEL");
    for _ in 0..4 {
        press(&mut s, &v, "BUTTON_WHEEL");
    }
    write(&s.picture(&v), "wifi-password.png");
    press(&mut s, &v, "BUTTON_SCREEN_7");
    v.wifi.hotspot = true;
    v.wifi.hotspot_name = "DECKARD Plus".into();
    v.wifi.hotspot_password = "k3epITs4fe".into();
    v.wifi.status = "Hotspot on (10.42.0.1)".into();
    write(&s.picture(&v), "wifi-hotspot.png");
    v.wifi.files_available = true;
    v.wifi.files = true;
    v.wifi.files_port = 80;
    v.wifi.files_password = "Korg-5678".into();
    v.wifi.ssh_available = true;
    v.wifi.ssh = true;
    v.wifi.ssh_password = "Moog-1234".into();
    v.wifi.address = "10.42.0.1".into();
    v.wifi.paired = vec!["Studio Mac".into()];
    write(&s.picture(&v), "wifi-everything.png");
    (v.wifi.hotspot, v.wifi.address, v.wifi.status) = (false, "192.168.1.50".into(), "Connected to Home (192.168.1.50)".into());
    turn(&mut s, &v, -9);
    write(&s.picture(&v), "wifi-connected.png");
    press(&mut s, &v, "BUTTON_SCREEN_4");
    write(&s.picture(&v), "wifi-ask.png");
    let (mut s, v) = (Surface::new(), view());
    on_wifi_tab(&mut s, &v);
    write(&s.picture(&v), "settings-wifi-desktop.png");
}

#[test]
fn hardware_has_a_theme_knob() {
    let (mut s, v) = (Surface::new(), view());
    press(&mut s, &v, "BUTTON_SETTINGS");
    for _ in 0..3 {
        press(&mut s, &v, "BUTTON_SCREEN_6");
    }
    assert!(shows(&s, &v, "THEME"), "{:?}", s.screen_text(&v));
    let now = Instant::now();
    assert_eq!(s.event(&Event::Knob(7, 0.1), &v, now), [Action::Setting("theme", 0, 1)]);
}

/// A new theme reloads the scripts: Settings stays on its tab.
#[test]
fn a_new_theme_keeps_the_settings_tab() {
    let (mut s, v) = (Surface::new(), view());
    press(&mut s, &v, "BUTTON_SETTINGS");
    for _ in 0..3 {
        press(&mut s, &v, "BUTTON_SCREEN_6");
    }
    let other = s.themes().into_iter().find(|t| t != s.theme()).unwrap();
    s.set_theme(&other);
    assert_eq!(s.page(), "settings");
    assert!(shows(&s, &v, "THEME"), "HARDWARE still: {:?}", s.screen_text(&v));
}

/// A password kept from before is used again, without asking.
#[test]
fn ssh_turns_on_again_with_the_password_it_had() {
    let (mut s, mut v) = (Surface::new(), wifi_view());
    v.wifi.ssh_available = true;
    v.wifi.ssh_password = "Moog-1234".into();
    on_wifi_tab(&mut s, &v);
    assert!(!shows(&s, &v, "Moog-1234"), "not shown while it's off");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_2"), [Action::Ssh(true)]);
    assert_eq!(s.take_ssh_password(), None);
}

/// The first time, FILES asks for a password, one made up to begin with.
#[test]
fn files_asks_for_a_password_the_first_time() {
    let (mut s, mut v) = (Surface::new(), wifi_view());
    v.wifi.files_available = true;
    on_wifi_tab(&mut s, &v);
    assert!(press(&mut s, &v, "BUTTON_SCREEN_3").is_empty(), "the password first");
    assert!(shows(&s, &v, "PASSWORD FOR THE FILES"), "{:?}", s.screen_text(&v));
    press(&mut s, &v, "BUTTON_WHEEL");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::Files(true)]);
    assert_eq!(s.take_files_password().map(|p| p.len()), Some(11));
    assert_eq!(s.page(), "settings");
}

/// SHIFT + SSH and SHIFT + FILES change the passwords, from what they are.
#[test]
fn shift_changes_the_passwords() {
    let (mut s, mut v) = (Surface::new(), wifi_view());
    (v.wifi.ssh_available, v.wifi.ssh, v.wifi.ssh_password) = (true, true, "Moog-1234".into());
    (v.wifi.files_available, v.wifi.files, v.wifi.files_password) = (true, true, "Korg-5678".into());
    on_wifi_tab(&mut s, &v);
    for (button, was) in [("BUTTON_SCREEN_2", "Moog-1234"), ("BUTTON_SCREEN_3", "Korg-5678")] {
        s.event(&Event::Button("BUTTON_SHIFT", true), &v, Instant::now());
        assert!(shows(&s, &v, "CHANGE SSH") && shows(&s, &v, "CHANGE FILES"), "{:?}", s.screen_text(&v));
        assert!(press(&mut s, &v, button).is_empty());
        s.event(&Event::Button("BUTTON_SHIFT", false), &v, Instant::now());
        assert!(shows(&s, &v, was), "{:?}", s.screen_text(&v));
        press(&mut s, &v, "BUTTON_WHEEL");
        press(&mut s, &v, "BUTTON_SCREEN_8");
    }
    assert_eq!(s.take_ssh_password(), Some("Moog-1234A".into()));
    assert_eq!(s.take_files_password(), Some("Korg-5678A".into()));
}

/// PASSWORDS, the tab's first button, does as SHIFT does, for whoever doesn't know of it.
#[test]
fn passwords_shows_the_way_to_change_them() {
    let (mut s, mut v) = (Surface::new(), wifi_view());
    (v.wifi.ssh_available, v.wifi.ssh, v.wifi.ssh_password) = (true, true, "Moog-1234".into());
    (v.wifi.files_available, v.wifi.files, v.wifi.files_password) = (true, true, "Korg-5678".into());
    on_wifi_tab(&mut s, &v);
    assert!(shows(&s, &v, "PASSWORDS"), "{:?}", s.screen_text(&v));
    assert!(press(&mut s, &v, "BUTTON_SCREEN_1").is_empty());
    assert!(shows(&s, &v, "CHANGE SSH") && shows(&s, &v, "CHANGE FILES"), "{:?}", s.screen_text(&v));
    assert!(press(&mut s, &v, "BUTTON_SCREEN_3").is_empty(), "not off");
    assert!(shows(&s, &v, "PASSWORD FOR THE FILES") && shows(&s, &v, "Korg-5678"), "{:?}", s.screen_text(&v));
    press(&mut s, &v, "BUTTON_SCREEN_7");
    assert!(shows(&s, &v, "FILES") && !shows(&s, &v, "CHANGE FILES"), "the buttons as they were");
    press(&mut s, &v, "BUTTON_SCREEN_1");
    press(&mut s, &v, "BUTTON_SCREEN_1");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_2"), [Action::Ssh(false)], "PASSWORDS again: back");
}

#[test]
fn no_passwords_button_where_there_are_none() {
    let (mut s, v) = (Surface::new(), wifi_view());
    on_wifi_tab(&mut s, &v);
    assert!(!shows(&s, &v, "PASSWORDS") && shows(&s, &v, "SETTINGS"), "{:?}", s.screen_text(&v));
}
