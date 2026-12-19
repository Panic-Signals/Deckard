use super::card::*;
use crate::file_server::FileServer;
use std::path::Path;
use std::time::{Instant, SystemTime};

/// Send a file, see it listed and its folder named, fetch it back: alike for both cards.
fn round_trip(card: &dyn Card, root: &Path) {
    let here = tempfile::tempdir().unwrap();
    let src = here.path().join("k.wav");
    std::fs::write(&src, b"RIFFkick").unwrap();
    let t = Tally::default();
    card.send(&src, "Native Instruments/Deep Matter/Samples/k.wav", 1_700_000_000, &t).unwrap();
    assert_eq!(std::fs::read(root.join("Native Instruments/Deep Matter/Samples/k.wav")).unwrap(), b"RIFFkick");
    assert_eq!(t.bytes.load(std::sync::atomic::Ordering::Relaxed), 8, "counted");
    let list = card.list("Native Instruments").unwrap();
    let s = list["Native Instruments/Deep Matter/Samples/k.wav"];
    assert_eq!((s.size, s.modified), (8, 1_700_000_000), "its time kept");
    assert_eq!(card.folders("Native Instruments").unwrap(), ["Deep Matter"]);
    let back = here.path().join("back/k.wav");
    card.fetch("Native Instruments/Deep Matter/Samples/k.wav", &back, 1_700_000_000, &t).unwrap();
    assert_eq!(std::fs::read(&back).unwrap(), b"RIFFkick");
    let m = std::fs::metadata(&back).unwrap().modified().unwrap().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
    assert_eq!(m, 1_700_000_000);
    assert!(card.space().unwrap().1 > 0);
}

#[test]
fn a_card_in_a_card_reader() {
    let root = tempfile::tempdir().unwrap();
    round_trip(&Reader { root: root.path().to_path_buf() }, root.path());
    assert!(Reader { root: root.path().to_path_buf() }.list("../x").is_err(), "nothing outside the card");
}

#[test]
fn a_maschine_over_wifi_paired_with_its_code() {
    let root = tempfile::tempdir().unwrap();
    let mut f = FileServer::with(root.path().to_path_buf(), vec![0]);
    f.set(true);
    let address = format!("127.0.0.1:{}", f.port());
    let hi = hello(&address, None).unwrap();
    assert_eq!((hi["name"].as_str(), hi["paired"].as_bool()), (Some("DECKARD Plus"), Some(false)));
    ask_code(&address).unwrap();
    let code = f.sync().lock().unwrap().code_showing(Instant::now()).unwrap().to_string();
    assert!(pair(&address, "000000", "Studio Mac").is_err_and(|e| e.contains("not the code")));
    let token = pair(&address, &code, "Studio Mac").unwrap();
    assert_eq!(hello(&address, Some(&token)).unwrap()["paired"], true);
    round_trip(&Wifi::new(&address, &token), root.path());
    let stranger = Wifi::new(&address, "nope");
    assert!(stranger.list("").is_err_and(|e| e.contains("pair again")));
}

#[test]
fn paths_are_encoded_for_urls() {
    assert_eq!(encode("Native Instruments/Maschine 3/Song #1.mxprj"), "Native%20Instruments/Maschine%203/Song%20%231.mxprj");
}

/// The Maschine+'s USB stick is the folder `USB stick` beside the card's: what goes there
/// lands on it, and it has its own space. A Maschine+ without one (an earlier DECKARD, or
/// a card in a reader) says so.
#[test]
fn the_usb_stick_beside_the_card() {
    let (card, stick) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut f = FileServer::with(card.path().to_path_buf(), vec![0]).and_stick(stick.path().to_path_buf());
    f.set(true);
    let address = format!("127.0.0.1:{}", f.port());
    let code = f.sync().lock().unwrap().ask_code(Instant::now());
    let token = pair(&address, &code, "Studio Mac").unwrap();
    let wifi = Wifi::new(&address, &token);
    assert!(wifi.stick().unwrap().is_some_and(|(free, total)| free > 0 && free < total));
    let src = card.path().join("k.wav");
    std::fs::write(&src, b"RIFFkick").unwrap();
    let t = Tally::default();
    let to = format!("{STICK}/Native Instruments/Utopia/k.wav");
    wifi.send(&src, &to, 1_700_000_000, &t).unwrap();
    assert_eq!(std::fs::read(stick.path().join("Native Instruments/Utopia/k.wav")).unwrap(), b"RIFFkick");
    assert_eq!(wifi.folders(&format!("{STICK}/Native Instruments")).unwrap(), ["Utopia"]);
    assert_eq!(wifi.list(&format!("{STICK}/Native Instruments/Utopia")).unwrap()[&to].size, 8);
    let back = card.path().join("back.wav");
    wifi.fetch(&to, &back, 1_700_000_000, &t).unwrap();
    assert_eq!(std::fs::read(&back).unwrap(), b"RIFFkick");
    assert!(wifi.folders("").unwrap().is_empty(), "nothing on the card");

    let mut old = FileServer::with(card.path().to_path_buf(), vec![0]);
    old.set(true);
    let address = format!("127.0.0.1:{}", old.port());
    let code = old.sync().lock().unwrap().ask_code(Instant::now());
    let token = pair(&address, &code, "Studio Mac").unwrap();
    assert_eq!(Wifi::new(&address, &token).stick(), Ok(None));
    assert_eq!(Reader { root: card.path().to_path_buf() }.stick(), Ok(None));
}

/// A link to a folder isn't a file to send (Kontakt 8's folder has two, in a Mac
/// framework): one to a folder already there is left out, one elsewhere is gone into, once.
#[cfg(unix)]
#[test]
fn links_to_folders_arent_files() {
    use std::os::unix::fs::symlink;
    let (dir, away) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let root = dir.path();
    std::fs::create_dir_all(root.join("Versions/A")).unwrap();
    std::fs::write(root.join("Versions/A/lib"), b"12345").unwrap();
    symlink("A", root.join("Versions/Current")).unwrap();
    symlink("Versions/Current/lib", root.join("lib")).unwrap();
    symlink("nowhere", root.join("broken")).unwrap();
    std::fs::write(away.path().join("kick.wav"), b"RIFF").unwrap();
    symlink(away.path(), away.path().join("round")).unwrap();
    symlink(away.path(), root.join("Drums")).unwrap();
    let mut l = super::plan::Listing::new();
    super::card::walk(root, root, &mut l);
    let got: Vec<(&str, u64)> = l.iter().map(|(p, s)| (p.as_str(), s.size)).collect();
    assert_eq!(got, [("Drums/kick.wav", 4), ("Versions/A/lib", 5), ("lib", 5)]);
}

/// A file that can't be read here is said so, not that the Maschine+ can't be reached.
#[cfg(unix)]
#[test]
fn a_file_that_cant_be_read_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let to = super::card::Wifi::new(&l.local_addr().unwrap().to_string(), "token");
    let e = super::card::Card::send(&to, dir.path(), "x/y.wav", 0, &super::card::Tally::default()).unwrap_err();
    assert!(e.contains(&dir.path().display().to_string()) && !e.contains("reach"), "{e}");
}
