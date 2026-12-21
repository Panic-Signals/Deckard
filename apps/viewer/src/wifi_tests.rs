//! Wi-Fi on the Maschine+ (Settings ▸ WI-FI), with a stand-in nmcli that answers as
//! NetworkManager's does and keeps the arguments it was given.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::wifi::{Network, Wifi, parse_list};

fn net(ssid: &str, signal: u8, secure: bool, in_use: bool) -> Network {
    Network { ssid: ssid.into(), signal, secure, in_use, saved: false }
}

#[test]
fn the_list_reads_nmclis_terse_output() {
    let out = "\
 :Cafe:40:
*:Home\\: 5G:72:WPA2
 :Home\\: 5G:30:WPA2
 ::80:WPA2
 :Neighbour:91:WPA1 WPA2
";
    assert_eq!(
        parse_list(out),
        [net("Home: 5G", 72, true, true), net("Neighbour", 91, true, false), net("Cafe", 40, false, false)],
        "the one in use first, then by signal; hidden (nameless) ones and the weaker of a name's left out"
    );
}

/// A stand-in nmcli in `dir`: lists two networks (Home in use when `HOME_IN_USE`
/// exists), saved connections, and connects unless the password is "wrong". Each call's
/// arguments go to `calls`, a line each, `|`-joined.
fn fake(dir: &Path) -> PathBuf {
    let p = dir.join("nmcli");
    std::fs::write(
        &p,
        format!(
            r#"#!/bin/bash
d="{d}"
(IFS='|'; echo "$*") >> "$d/calls"
case "$*" in
    *"device wifi list"*)
        if [ -e "$d/HOME_IN_USE" ]; then echo '*:Home:70:WPA2'; else echo ' :Home:70:WPA2'; fi
        echo ' :Cafe:50:'
        echo ' :Saved Place:40:WPA2' ;;
    *"device wifi hotspot"*) touch "$d/HOTSPOT" "$d/MADE"; echo "Device 'wlp1s0' successfully activated" ;;
    *"connection up DECKARD Hotspot"*) touch "$d/HOTSPOT" ;;
    *"connection down DECKARD Hotspot"*) rm -f "$d/HOTSPOT" ;;
    *"802-11-wireless-security.psk"*) echo 'k3ep-it-s4fe' ;;
    *"--active"*)
        if [ -e "$d/HOTSPOT" ]; then echo 'DECKARD Hotspot:802-11-wireless'
        elif [ -e "$d/HOME_IN_USE" ]; then echo 'Home:802-11-wireless'; fi ;;
    *"connection delete id "*) sed -i.bak "/^${{@: -1}}:/d" "$d/profiles" ;;
    *"connection show"*)
        cat "$d/profiles" 2> /dev/null
        echo 'Saved Place:802-11-wireless'; echo 'Wired:802-3-ethernet'
        if [ -e "$d/MADE" ]; then echo 'DECKARD Hotspot:802-11-wireless'; fi ;;
    *"device disconnect"*) rm -f "$d/HOME_IN_USE" ;;
    *"device wifi connect"*)
        grep -q "^$6:" "$d/profiles" 2> /dev/null || echo "$6:802-11-wireless" >> "$d/profiles"
        if [ -e "$d/REFUSED" ] && [ "$7" != password ] || [ "${{@: -1}}" = wrong ]; then echo "Error: Connection activation failed: Secrets were required, but not provided." >&2; exit 4; fi
        touch "$d/HOME_IN_USE"
        echo "Device 'wlp1s0' successfully activated" ;;
    *"DEVICE,TYPE"*) echo 'wlp1s0:wifi'; echo 'lo:loopback' ;;
    *"IP4.ADDRESS"*) if [ -e "$d/HOTSPOT" ]; then echo '10.42.0.1/24'; else echo '192.168.1.23/24'; fi ;;
esac
"#,
            d = dir.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    p
}

/// Wait for what `w` is doing to finish.
fn settle(w: &mut Wifi) {
    let until = Instant::now() + Duration::from_secs(10);
    while w.view().busy {
        w.poll();
        assert!(Instant::now() < until, "nmcli didn't finish");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn calls(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("calls")).unwrap_or_default()
}

#[test]
fn without_nmcli_there_is_no_wifi_to_set() {
    let mut w = Wifi::default();
    w.scan();
    assert!(!w.view().available && !w.view().busy);
}

#[test]
fn a_scan_lists_the_networks_and_which_are_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Wifi::with(fake(dir.path()));
    w.scan();
    assert!(w.view().busy, "it searches in the background");
    settle(&mut w);
    let v = w.view();
    let names: Vec<_> = v.networks.iter().map(|n| (n.ssid.as_str(), n.secure, n.saved)).collect();
    assert_eq!(names, [("Home", true, false), ("Cafe", false, false), ("Saved Place", true, true)]);
    assert!(calls(dir.path()).contains("--rescan|yes"), "{}", calls(dir.path()));
}

/// Opening the tab lists what NetworkManager saw last, without a search (which lets the
/// Wi-Fi move to another access point and get another address).
#[test]
fn looking_lists_the_networks_without_a_search() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Wifi::with(fake(dir.path()));
    w.look();
    settle(&mut w);
    assert_eq!(w.view().networks.len(), 3);
    assert!(calls(dir.path()).contains("--rescan|no"), "{}", calls(dir.path()));
    assert!(!calls(dir.path()).contains("--rescan|yes"), "{}", calls(dir.path()));
}

#[test]
fn connecting_with_a_password_joins_and_says_where_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Wifi::with(fake(dir.path()));
    w.connect("Home", Some("correct horse".into()));
    assert!(w.view().status.contains("Connecting to Home"), "{}", w.view().status);
    settle(&mut w);
    let v = w.view();
    assert_eq!(v.status, "Connected to Home (192.168.1.23)");
    assert!(v.networks.first().is_some_and(|n| n.ssid == "Home" && n.in_use), "the list again, Home in use");
    assert!(calls(dir.path()).contains("device|wifi|connect|Home|password|correct horse"), "{}", calls(dir.path()));
}

#[test]
fn a_wrong_password_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Wifi::with(fake(dir.path()));
    w.connect("Home", Some("wrong".into()));
    settle(&mut w);
    let s = w.view().status;
    assert!(s.starts_with("Couldn't connect to Home") && s.contains("Secrets were required"), "{s}");
}

#[test]
fn a_saved_or_open_network_connects_without_a_password() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Wifi::with(fake(dir.path()));
    w.connect("Cafe", None);
    settle(&mut w);
    assert!(calls(dir.path()).lines().any(|l| l.ends_with("device|wifi|connect|Cafe")), "{}", calls(dir.path()));
}

#[test]
fn the_hotspot_starts_with_a_password_to_show_and_stops() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Wifi::with(fake(dir.path()));
    w.connect("Home", Some("right".into()));
    settle(&mut w);
    assert!(w.view().networks[0].in_use);
    w.hotspot(true);
    settle(&mut w);
    let v = w.view();
    assert!(v.hotspot, "{}", v.status);
    assert_eq!((v.hotspot_name.as_str(), v.hotspot_password.as_str()), ("DECKARD Plus", "k3ep-it-s4fe"));
    assert!(v.status.starts_with("Hotspot on"), "{}", v.status);
    assert!(v.networks.iter().all(|n| !n.in_use), "it left the network it was on");
    let made = calls(dir.path());
    assert!(made.contains("device|wifi|hotspot|ifname|wlp1s0|con-name|DECKARD Hotspot|ssid|DECKARD Plus|password|"), "{made}");
    assert_eq!(v.address, "10.42.0.1");
    w.hotspot(false);
    settle(&mut w);
    let v = w.view();
    assert!(!v.hotspot);
    assert_eq!((v.address.as_str(), v.status.as_str()), ("192.168.1.23", "Connected to Home"), "on the network it left again");
    assert!(calls(dir.path()).contains("connection|down|DECKARD Hotspot"));
    // The next time: the same network, its password kept.
    w.hotspot(true);
    settle(&mut w);
    assert!(w.view().hotspot);
    assert!(calls(dir.path()).contains("connection|up|DECKARD Hotspot"), "{}", calls(dir.path()));
}

#[test]
fn a_network_is_left_and_stays_listed() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Wifi::with(fake(dir.path()));
    w.connect("Home", Some("right".into()));
    settle(&mut w);
    assert!(w.view().networks[0].in_use);
    w.disconnect();
    settle(&mut w);
    let v = w.view();
    assert_eq!((v.status.as_str(), v.address.as_str()), ("Disconnected", ""));
    assert!(v.networks.iter().any(|n| n.ssid == "Home") && v.networks.iter().all(|n| !n.in_use));
    // (The device, not the connection: one from the SD card's wifi.txt has another name.)
    assert!(calls(dir.path()).contains("device|disconnect|wlp1s0"), "{}", calls(dir.path()));
}

#[test]
fn a_scan_sees_the_hotspot_on() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("HOTSPOT"), "").unwrap();
    let mut w = Wifi::with(fake(dir.path()));
    w.scan();
    settle(&mut w);
    assert!(w.view().hotspot && w.view().status.starts_with("Hotspot on"), "{}", w.view().status);
}

#[test]
fn a_hotspot_password_is_ten_letters_and_digits() {
    let p = crate::wifi::new_password();
    assert_eq!(p.len(), 10);
    assert!(p.chars().all(|c| c.is_ascii_alphanumeric()), "{p}");
    assert_ne!(p, crate::wifi::new_password());
}

/// A password typed wrong isn't kept: the network asks for it again.
#[test]
fn a_wrong_password_isnt_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Wifi::with(fake(dir.path()));
    w.connect("Home", Some("wrong".into()));
    settle(&mut w);
    let home = |w: &Wifi| w.view().networks.into_iter().find(|n| n.ssid == "Home").unwrap();
    assert!(!home(&w).saved);
    w.scan();
    settle(&mut w);
    assert!(!home(&w).saved, "{}", calls(dir.path()));
    w.connect("Home", Some("right".into()));
    settle(&mut w);
    assert!(home(&w).saved && home(&w).in_use);
}

/// A saved network whose password was changed at the router asks for the new one, which
/// takes the old one's place.
#[test]
fn a_saved_network_that_refuses_asks_for_its_password_again() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("profiles"), "Home:802-11-wireless\n").unwrap();
    std::fs::write(dir.path().join("REFUSED"), "").unwrap();
    let mut w = Wifi::with(fake(dir.path()));
    let home = |w: &Wifi| w.view().networks.into_iter().find(|n| n.ssid == "Home").unwrap();
    w.scan();
    settle(&mut w);
    assert!(home(&w).saved);
    w.connect("Home", None);
    settle(&mut w);
    assert!(!home(&w).saved, "asked for at the next CONNECT: {}", w.view().status);
    w.look();
    settle(&mut w);
    assert!(!home(&w).saved, "still, after the list is read again");
    w.connect("Home", Some("new one".into()));
    settle(&mut w);
    assert!(home(&w).saved && home(&w).in_use);
    let calls = calls(dir.path());
    let (old, new) = (calls.find("connection|delete|id|Home").unwrap(), calls.find("password|new one").unwrap());
    assert!(old < new, "{calls}");
}
