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
    let code = f.sync().lock().unwrap().ask_code(Instant::now()).unwrap();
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
    let code = old.sync().lock().unwrap().ask_code(Instant::now()).unwrap();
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

/// Cancel in the middle of a file stops it there (and leaves nothing behind).
#[test]
fn cancel_stops_in_the_middle_of_a_file() {
    use std::sync::atomic::Ordering;
    struct Endless(std::sync::Arc<Tally>);
    impl std::io::Read for Endless {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.cancel.store(true, Ordering::Relaxed);
            Ok(buf.len())
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("big.wav");
    let (tx, rx) = std::sync::mpsc::channel();
    let t = std::sync::Arc::new(Tally::default());
    let file = to.clone();
    std::thread::spawn(move || tx.send(write_file(&mut Endless(t.clone()), None, &file, 0, &t)));
    let done = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("it stops");
    assert!(done.is_err());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

/// A Maschine+ that goes away in the middle of a file (no Wi-Fi, switched off) ends the
/// copy, both ways.
#[test]
fn a_maschine_lost_in_the_middle_of_a_file_ends_the_copy() {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = l.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let mut open = Vec::new();
        for s in l.incoming().flatten() {
            let mut s = s;
            let mut head = [0; 3];
            if s.read_exact(&mut head).is_ok() && &head == b"GET" {
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\nRIFF");
            }
            open.push(s);
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let big = dir.path().join("big.wav");
    std::fs::File::create(&big).unwrap().set_len(64 << 20).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let back = dir.path().join("back.wav");
    std::thread::spawn(move || {
        let wifi = Wifi::patient(&address, "token", std::time::Duration::from_millis(300));
        let _ = tx.send(wifi.fetch("a.wav", &back, 0, &Tally::default()));
        let _ = tx.send(wifi.send(&big, "big.wav", 0, &Tally::default()));
    });
    for way in ["fetched", "sent"] {
        let done = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap_or_else(|_| panic!("{way}: still waiting"));
        assert!(done.is_err(), "{way}");
    }
}

/// The card keeps the id it was given, read alike in a reader and over Wi-Fi.
#[test]
fn a_card_keeps_its_id() {
    let root = tempfile::tempdir().unwrap();
    let mut f = FileServer::with(root.path().to_path_buf(), vec![0]);
    f.set(true);
    let address = format!("127.0.0.1:{}", f.port());
    let code = f.sync().lock().unwrap().ask_code(Instant::now()).unwrap();
    let wifi = Wifi::new(&address, &pair(&address, &code, "Studio Mac").unwrap());
    let reader = Reader { root: root.path().to_path_buf() };
    assert_eq!((wifi.id(), reader.id()), (Ok(None), Ok(None)));
    let id = named(&wifi).unwrap();
    assert_eq!((wifi.id(), reader.id()), (Ok(Some(id.clone())), Ok(Some(id.clone()))));
    assert_eq!(named(&reader), Ok(id));
}

/// Many files to a card in this computer at once: each in place with its time, nothing
/// left beside them, and one that can't be read said so without stopping the rest.
#[test]
fn a_card_reader_takes_many_files_at_once() {
    use super::batch::Outgoing;
    let root = tempfile::tempdir().unwrap();
    let here = tempfile::tempdir().unwrap();
    let mut files: Vec<Outgoing> = (0..40)
        .map(|i| {
            let from = here.path().join(format!("{i}.wav"));
            std::fs::write(&from, format!("RIFF{i}")).unwrap();
            Outgoing { from, path: format!("DECKARD/From Desktop/w/{i}.wav"), modified: 1_700_000_000 + i, size: 5 }
        })
        .collect();
    files.insert(3, Outgoing { from: here.path().join("gone.wav"), path: "DECKARD/gone.wav".into(), modified: 1, size: 1 });
    let card = Reader { root: root.path().to_path_buf() };
    let done = card.send_many(&files, &Tally::default());
    assert_eq!(done.len(), 41);
    assert!(done[3].is_err());
    assert!(done.iter().enumerate().all(|(i, r)| i == 3 || r.is_ok()), "{done:?}");
    let list = card.list("DECKARD").unwrap();
    assert_eq!(list.len(), 40, "nothing beside them: {:?}", list.keys().collect::<Vec<_>>());
    assert_eq!(list["DECKARD/From Desktop/w/7.wav"].modified, 1_700_000_007);
    assert_eq!(std::fs::read(root.path().join("DECKARD/From Desktop/w/39.wav")).unwrap(), b"RIFF39");
}

/// A project open on the Maschine+ isn't sent: it says so, and it's sent next time.
#[test]
fn a_project_open_on_the_maschine_waits() {
    let root = tempfile::tempdir().unwrap();
    let mut f = FileServer::with(root.path().to_path_buf(), vec![0]);
    f.set(true);
    let address = format!("127.0.0.1:{}", f.port());
    let code = f.sync().lock().unwrap().ask_code(Instant::now()).unwrap();
    let wifi = Wifi::new(&address, &pair(&address, &code, "Studio Mac").unwrap());
    f.sync().lock().unwrap().set_open(Some("Projects/Tape.mxprj".into()));
    let here = tempfile::tempdir().unwrap();
    let tape = here.path().join("Tape.mxprj");
    std::fs::write(&tape, b"from the desktop").unwrap();
    let e = wifi.send(&tape, "Projects/Tape.mxprj", 1_700_000_000, &Tally::default()).unwrap_err();
    assert_eq!(e, format!("Tape.mxprj: {}", super::card::OPEN));
}

/// A Maschine+ that announces itself but whose server is off (FILES off, nothing paired)
/// doesn't answer: asking it for a code says to turn on FILES.
#[test]
fn a_maschine_not_answering_is_told_to_turn_on_files() {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let e = ask_code(&format!("127.0.0.1:{port}")).unwrap_err();
    assert_eq!(e, FILES_OFF);
}
