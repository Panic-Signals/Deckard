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
