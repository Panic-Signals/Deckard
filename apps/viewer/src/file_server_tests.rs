//! The Maschine+'s file server (Settings ▸ WI-FI ▸ FILES): the SD card in a browser.
//! Each test serves a temporary folder on a free port and talks HTTP to it.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;

use crate::file_server::{FileServer, resolve};

const PASSWORD: &str = "Moog & 1234+";

/// Logged in with [`PASSWORD`]: a request (`head` without its blank line) and the reply's
/// status and body.
fn ask(port: u16, head: &str, body: &[u8]) -> (u16, String) {
    let (status, _, cookie) = log_in(port, "/", PASSWORD);
    assert_eq!(status, 303);
    let (status, _, body) = raw(port, &format!("{head}\r\nCookie: other=1; {cookie}"), body);
    (status, body)
}

/// The password typed on the page at `url`: the status, where it goes on to, and the cookie.
fn log_in(port: u16, url: &str, password: &str) -> (u16, String, String) {
    let typed: String = password.bytes().map(|b| if b == b' ' { "+".into() } else { format!("%{b:02X}") }).collect();
    let (status, head, _) = raw(port, &format!("POST {url} HTTP/1.1"), format!("password={typed}").as_bytes());
    let header = |name: &str| head.lines().find_map(|l| l.strip_prefix(name)).unwrap_or("").trim().to_string();
    (status, header("Location:"), header("Set-Cookie:").split(';').next().unwrap_or("").to_string())
}

/// A request and its reply: status, head and body.
fn raw(port: u16, head: &str, body: &[u8]) -> (u16, String, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(format!("{head}\r\nHost: x\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes()).unwrap();
    s.write_all(body).unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).unwrap();
    let text = String::from_utf8_lossy(&out).into_owned();
    let status = text.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (status, head.to_string(), body.to_string())
}

fn serving(root: &Path) -> FileServer {
    let mut f = FileServer::with(root.to_path_buf(), vec![0]);
    f.set_password(PASSWORD);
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
    f.set_password(PASSWORD);
    f.set(true);
    let (_, page) = ask(f.port(), "GET / HTTP/1.1", b"");
    assert!(page.contains(r#"href="/USB%20stick/""#), "{page}");
    let (_, page) = ask(f.port(), "GET /USB%20stick/ HTTP/1.1", b"");
    assert!(page.contains(r#"href="/USB%20stick/a.txt""#) && !page.contains("SD card"), "{page}");
    assert_eq!(ask(f.port(), "GET /USB%20stick/a.txt HTTP/1.1", b""), (200, "hello".into()));
    assert_eq!(ask(f.port(), "GET /USB%20stick/../../etc/hosts HTTP/1.1", b"").0, 404);
}

/// Without the password there's only the page that asks for it, whatever is asked for.
#[test]
fn nothing_is_served_before_the_password() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("secret.wav"), b"RIFF").unwrap();
    let f = serving(dir.path());
    for url in ["/", "/secret.wav", "/nothing.wav"] {
        let (status, _, page) = raw(f.port(), &format!("GET {url} HTTP/1.1"), b"");
        assert_eq!(status, 401, "{url}");
        assert!(page.contains(r#"type="password""#) && !page.contains("secret") && !page.contains("RIFF"), "{page}");
    }
    assert_eq!(raw(f.port(), "PUT /new.wav HTTP/1.1", b"x").0, 401);
    assert_eq!(raw(f.port(), "PUT /folder/ HTTP/1.1", b"").0, 401);
    assert!(!dir.path().join("new.wav").exists() && !dir.path().join("folder").exists());
    assert_eq!(raw(f.port(), "GET / HTTP/1.1\r\nCookie: deckard=", b"").0, 401, "an empty cookie");
    assert_eq!(raw(f.port(), "GET / HTTP/1.1\r\nCookie: deckard=made-up", b"").0, 401);
}

/// The right password goes on to the page asked for, here and nowhere else.
#[test]
fn the_password_lets_in_and_a_wrong_one_doesnt() {
    let dir = tempfile::tempdir().unwrap();
    let f = serving(dir.path());
    let (status, _, cookie) = log_in(f.port(), "/", "Moog-9999");
    assert_eq!((status, cookie.as_str()), (401, ""));
    let (status, to, cookie) = log_in(f.port(), "/Native%20Instruments/", PASSWORD);
    assert_eq!((status, to.as_str()), (303, "/Native%20Instruments/"));
    assert_eq!(raw(f.port(), &format!("GET / HTTP/1.1\r\nCookie: {cookie}"), b"").0, 200);
    for away in ["//example.com/", "/\\example.com/"] {
        assert_eq!(log_in(f.port(), away, PASSWORD).1, "/example.com/", "{away}");
    }
}

/// A new password ends the sessions the old one let in.
#[test]
fn a_new_password_logs_everyone_out() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = serving(dir.path());
    let cookie = log_in(f.port(), "/", PASSWORD).2;
    f.set_password("Korg-5678");
    assert_eq!(raw(f.port(), &format!("GET / HTTP/1.1\r\nCookie: {cookie}"), b"").0, 401);
    assert_eq!(log_in(f.port(), "/", PASSWORD).0, 401);
    assert_eq!(log_in(f.port(), "/", "Korg-5678").0, 303);
}

/// The password stays when FILES is switched off and on, and after a restart, in a file only
/// DECKARD reads; with none set yet, one is made up rather than left open.
#[test]
fn the_password_is_kept() {
    let (dir, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let file = home.path().join("files-password");
    let new = || FileServer::with(dir.path().to_path_buf(), vec![0]).keeping_password(file.clone());
    let mut f = new();
    assert_eq!(f.password(), "");
    f.set(true);
    let made = f.password().to_string();
    assert_eq!(made.len(), 10);
    f.set(false);
    f.set(true);
    assert_eq!(f.password(), made);
    assert_eq!(new().password(), made, "after a restart");
    assert!(!f.set_password("short"), "8 characters at least");
    assert_eq!(f.password(), made);
    assert!(f.set_password("Korg-5678"));
    assert_eq!(new().password(), "Korg-5678");
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&file).unwrap().permissions()) & 0o777, 0o600);
}

/// A request whose head never ends is refused, not kept in memory until there's none left.
#[test]
fn an_endless_request_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let f = serving(dir.path());
    let mut s = TcpStream::connect(("127.0.0.1", f.port())).unwrap();
    s.set_write_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
    let mut sent = 0;
    // (No line end: the server takes what fits in a head and hangs up.)
    while sent < 64 << 20 {
        match s.write(&[b'a'; 64 * 1024]) {
            Ok(n) => sent += n,
            Err(_) => break,
        }
    }
    assert!(sent < 64 << 20, "it took {sent} bytes");
}

/// Someone guessing at one address waits out each wrong password; who types the right one
/// at another gets in meanwhile.
#[test]
fn guessing_keeps_nobody_else_out() {
    use crate::file_login::{Given, Login};
    let login = std::sync::Arc::new(Login::default());
    login.set(PASSWORD);
    let (them, me) = ("10.0.0.1".parse().unwrap(), "10.0.0.2".parse().unwrap());
    let guess = {
        let login = login.clone();
        std::thread::spawn(move || login.give("a guess", them))
    };
    std::thread::sleep(std::time::Duration::from_millis(200));
    let began = std::time::Instant::now();
    assert!(matches!(login.give(PASSWORD, me), Given::Cookie(_)));
    assert_eq!(login.give(PASSWORD, them), Given::Wait, "not even looked at");
    assert!(began.elapsed() < std::time::Duration::from_millis(500));
    assert_eq!(guess.join().unwrap(), Given::Wrong);
    assert!(matches!(login.give(PASSWORD, them), Given::Cookie(_)));
}

/// One address can't take every connection there is.
#[test]
fn connections_from_one_address_are_few() {
    let dir = tempfile::tempdir().unwrap();
    let f = serving(dir.path());
    let held: Vec<TcpStream> = (0..16).map(|_| TcpStream::connect(("127.0.0.1", f.port())).unwrap()).collect();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut one_more = TcpStream::connect(("127.0.0.1", f.port())).unwrap();
    one_more.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
    assert_eq!(one_more.read(&mut [0; 16]).unwrap_or(0), 0, "closed");
    drop(held);
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(raw(f.port(), "GET / HTTP/1.1", b"").0, 401, "room again");
}
