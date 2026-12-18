//! The Maschine+'s file server (Settings ▸ WI-FI ▸ FILES): the SD card in a browser.
//! Each test serves a temporary folder on a free port and talks HTTP to it.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;

use crate::file_server::{FileServer, resolve};

/// A request (`head` without its blank line) and the reply: status and body.
fn ask(port: u16, head: &str, body: &[u8]) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(format!("{head}\r\nHost: x\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes()).unwrap();
    s.write_all(body).unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).unwrap();
    let text = String::from_utf8_lossy(&out).into_owned();
    let status = text.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    let body = text.split_once("\r\n\r\n").map_or(String::new(), |(_, b)| b.to_string());
    (status, body)
}

fn serving(root: &Path) -> FileServer {
    let mut f = FileServer::with(root.to_path_buf(), vec![0]);
    f.set(true);
    assert!(f.on(), "{}", f.status());
    f
}

#[test]
fn the_folder_is_listed_with_links() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("Native Instruments")).unwrap();
    std::fs::write(dir.path().join("kick & snare.wav"), b"RIFF").unwrap();
    let f = serving(dir.path());
    let (status, page) = ask(f.port(), "GET / HTTP/1.1", b"");
    assert_eq!(status, 200);
    assert!(page.contains(r#"href="/Native%20Instruments/""#), "{page}");
    assert!(page.contains("kick &amp; snare.wav"), "names escaped: {page}");
    assert!(page.contains(r#"href="/kick%20%26%20snare.wav""#), "{page}");
}

#[test]
fn a_file_downloads() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("Loops")).unwrap();
    std::fs::write(dir.path().join("Loops/a b.txt"), b"hello").unwrap();
    let f = serving(dir.path());
    assert_eq!(ask(f.port(), "GET /Loops/a%20b.txt HTTP/1.1", b""), (200, "hello".into()));
    assert_eq!(ask(f.port(), "GET /Loops/missing.txt HTTP/1.1", b"").0, 404);
}

#[test]
fn a_file_uploads_into_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("Samples")).unwrap();
    let f = serving(dir.path());
    assert_eq!(ask(f.port(), "PUT /Samples/Moog%20bass.wav HTTP/1.1", b"RIFFdata").0, 201);
    assert_eq!(std::fs::read(dir.path().join("Samples/Moog bass.wav")).unwrap(), b"RIFFdata");
    assert!(!dir.path().join("Samples/Moog bass.wav.part").exists());
    assert_eq!(ask(f.port(), "PUT /Nowhere/x.wav HTTP/1.1", b"x").0, 404, "only into a folder that's there");
}

#[test]
fn a_folder_is_made() {
    let dir = tempfile::tempdir().unwrap();
    let f = serving(dir.path());
    assert_eq!(ask(f.port(), "PUT /New%20Kit/ HTTP/1.1", b"").0, 201);
    assert!(dir.path().join("New Kit").is_dir());
}

#[test]
fn nothing_outside_the_card_is_served() {
    let dir = tempfile::tempdir().unwrap();
    let card = dir.path().join("card");
    std::fs::create_dir(&card).unwrap();
    std::fs::write(dir.path().join("secret"), b"no").unwrap();
    let f = serving(&card);
    assert_eq!(ask(f.port(), "GET /../secret HTTP/1.1", b"").0, 404);
    assert_eq!(ask(f.port(), "GET /%2e%2e/secret HTTP/1.1", b"").0, 404);
    assert_eq!(ask(f.port(), "PUT /../planted HTTP/1.1", b"x").0, 404);
    assert!(!dir.path().join("planted").exists());
    assert!(resolve(&card, "/a/../../secret").is_none());
    assert_eq!(resolve(&card, "/a%20b/c"), Some(card.join("a b").join("c")));
}

#[test]
fn turned_off_it_stops_answering() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = serving(dir.path());
    let port = f.port();
    f.set(false);
    assert!(!f.on());
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
}

#[test]
fn without_a_card_there_is_no_server() {
    let mut f = FileServer::default();
    f.set(true);
    assert!(!f.available() && !f.on());
}

#[test]
fn the_settings_remember_it_on() {
    let s = crate::settings::Settings { file_server: true, ..Default::default() };
    assert!(crate::settings::Settings::parse(&s.to_text()).file_server);
    assert!(!crate::settings::Settings::parse("").file_server, "off at first");
}

/// The stick is a folder of the pages beside the card's.
#[test]
fn the_usb_stick_is_a_folder_of_the_pages() {
    let (card, stick) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(stick.path().join("a.txt"), b"hello").unwrap();
    let mut f = FileServer::with(card.path().to_path_buf(), vec![0]).and_stick(stick.path().to_path_buf());
    f.set(true);
    let (_, page) = ask(f.port(), "GET / HTTP/1.1", b"");
    assert!(page.contains(r#"href="/USB%20stick/""#), "{page}");
    let (_, page) = ask(f.port(), "GET /USB%20stick/ HTTP/1.1", b"");
    assert!(page.contains(r#"href="/USB%20stick/a.txt""#) && !page.contains("SD card"), "{page}");
    assert_eq!(ask(f.port(), "GET /USB%20stick/a.txt HTTP/1.1", b""), (200, "hello".into()));
    assert_eq!(ask(f.port(), "GET /USB%20stick/../../etc/hosts HTTP/1.1", b"").0, 404);
}
