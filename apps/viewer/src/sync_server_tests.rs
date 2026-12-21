//! The desktop's sync with the Maschine+ (`/_deckard/` on its file server): pairing with
//! a code shown on the controller, then listing, sending and fetching the card's files
//! with the token pairing gave.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use crate::file_server::FileServer;
use crate::sync_server::SyncState;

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

/// A server on a free port for `root`, FILES off, with one desktop paired: its token.
fn paired(root: &Path) -> (FileServer, String) {
    let mut f = FileServer::with(root.to_path_buf(), vec![0]);
    let token = {
        let mut s = f.sync().lock().unwrap();
        let code = s.ask_code(Instant::now()).unwrap();
        s.redeem(&code, "Studio Mac", Instant::now()).unwrap()
    };
    f.refresh();
    assert!(f.port() != 0, "a paired desktop keeps it running: {}", f.status());
    (f, token)
}

fn json(body: &str) -> serde_json::Value {
    serde_json::from_str(body).unwrap_or_else(|e| panic!("{e}: {body}"))
}

#[test]
fn a_code_pairs_once() {
    let mut s = SyncState::default();
    let now = Instant::now();
    let code = s.ask_code(now).unwrap();
    assert_eq!(code.len(), 6);
    assert!(code.bytes().all(|b| b.is_ascii_digit()));
    assert_eq!(s.code_showing(now), Some(code.as_str()), "shown on the controller");
    let token = s.redeem(&code, "Studio Mac", now).expect("the right code pairs");
    assert!(token.len() >= 32);
    assert!(s.authorized(&token));
    assert!(!s.authorized("nope"));
    assert_eq!(s.code_showing(now), None, "used up");
    assert_eq!(s.redeem(&code, "Other", now), None, "once only");
    assert_eq!(s.paired().len(), 1);
    assert!(s.take_paired_changed());
    assert!(!s.take_paired_changed());
}

#[test]
fn a_code_ends_after_two_minutes_or_five_wrong_tries() {
    let mut s = SyncState::default();
    let now = Instant::now();
    let code = s.ask_code(now).unwrap();
    assert_eq!(s.redeem(&code, "Late", now + Duration::from_secs(121)), None);
    let code = s.ask_code(now).unwrap();
    let wrong = if code == "000000" { "111111" } else { "000000" };
    for _ in 0..5 {
        assert_eq!(s.redeem(wrong, "Guess", now), None);
    }
    assert_eq!(s.redeem(&code, "Guess", now), None, "no more tries");
    assert_eq!(s.code_showing(now), None);
}

#[test]
fn forgetting_unpairs_every_desktop() {
    let mut s = SyncState::default();
    let now = Instant::now();
    let code = s.ask_code(now).unwrap();
    let token = s.redeem(&code, "Studio Mac", now).unwrap();
    s.forget();
    assert!(!s.authorized(&token));
    assert!(s.paired().is_empty());
}

#[test]
fn pairing_over_the_network() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = FileServer::with(dir.path().to_path_buf(), vec![0]);
    f.set(true);
    let (status, hello) = ask(f.port(), "GET /_deckard/hello HTTP/1.1", b"");
    assert_eq!(status, 200);
    assert_eq!(json(&hello)["paired"], false);
    assert_eq!(ask(f.port(), "POST /_deckard/pair HTTP/1.1", b"Studio Mac").0, 202);
    let code = f.sync().lock().unwrap().code_showing(Instant::now()).unwrap().to_string();
    assert_eq!(ask(f.port(), "POST /_deckard/pair/000000x HTTP/1.1", b"Studio Mac").0, 403);
    let (status, body) = ask(f.port(), &format!("POST /_deckard/pair/{code} HTTP/1.1"), b"Studio Mac");
    assert_eq!(status, 200, "{body}");
    let token = json(&body)["token"].as_str().unwrap().to_string();
    let (_, hello) = ask(f.port(), &format!("GET /_deckard/hello HTTP/1.1\r\nAuthorization: Bearer {token}"), b"");
    assert_eq!(json(&hello)["paired"], true);
    assert_eq!(f.sync().lock().unwrap().paired()[0].name, "Studio Mac");
}

#[test]
fn without_the_token_nothing_is_listed_sent_or_fetched() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.wav"), b"RIFF").unwrap();
    let (f, _) = paired(dir.path());
    for head in [
        "GET /_deckard/list/ HTTP/1.1",
        "GET /_deckard/files/a.wav HTTP/1.1",
        "GET /_deckard/space HTTP/1.1",
        "POST /_deckard/rescan HTTP/1.1",
    ] {
        assert_eq!(ask(f.port(), head, b"").0, 401, "{head}");
    }
    assert_eq!(ask(f.port(), "PUT /_deckard/files/b.wav HTTP/1.1\r\nAuthorization: Bearer wrong", b"x").0, 401);
    assert!(!dir.path().join("b.wav").exists());
}

#[test]
fn files_off_the_browser_pages_are_gone_but_the_sync_answers() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.wav"), b"RIFF").unwrap();
    let (f, token) = paired(dir.path());
    assert_eq!(ask(f.port(), "GET / HTTP/1.1", b"").0, 404);
    assert_eq!(ask(f.port(), "GET /a.wav HTTP/1.1", b"").0, 404);
    assert_eq!(ask(f.port(), "PUT /c.wav HTTP/1.1", b"x").0, 404);
    let auth = format!("Authorization: Bearer {token}");
    assert_eq!(ask(f.port(), &format!("GET /_deckard/files/a.wav HTTP/1.1\r\n{auth}"), b""), (200, "RIFF".into()));
}

#[test]
fn the_card_is_listed_with_sizes_and_times() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("Native Instruments/Deep Matter/Samples")).unwrap();
    std::fs::write(dir.path().join("Native Instruments/Deep Matter/Samples/k.wav"), b"RIFFkick").unwrap();
    std::fs::write(dir.path().join("Native Instruments/.DS_Store"), b"x").unwrap();
    std::fs::write(dir.path().join("Native Instruments/half.wav.part"), b"x").unwrap();
    let (f, token) = paired(dir.path());
    let auth = format!("Authorization: Bearer {token}");
    let (status, body) = ask(f.port(), &format!("GET /_deckard/list/Native%20Instruments/ HTTP/1.1\r\n{auth}"), b"");
    assert_eq!(status, 200, "{body}");
    let list = json(&body);
    let files = list["files"].as_array().unwrap();
    assert_eq!(files.len(), 1, "hidden and unfinished files left out: {body}");
    assert_eq!(files[0]["path"], "Native Instruments/Deep Matter/Samples/k.wav");
    assert_eq!(files[0]["size"], 8);
    assert!(files[0]["modified"].as_u64().unwrap() > 1_600_000_000);
    let (status, body) = ask(f.port(), &format!("GET /_deckard/list/Nowhere/ HTTP/1.1\r\n{auth}"), b"");
    assert_eq!((status, json(&body)["files"].as_array().unwrap().len()), (200, 0), "a folder not there yet: nothing in it");
}

#[test]
fn a_file_sent_makes_its_folders_and_keeps_its_time() {
    let dir = tempfile::tempdir().unwrap();
    let (f, token) = paired(dir.path());
    let head = format!(
        "PUT /_deckard/files/DECKARD/From%20Desktop/Users/a/k.wav HTTP/1.1\r\nAuthorization: Bearer {token}\r\nX-Deckard-Modified: 1700000000"
    );
    assert_eq!(ask(f.port(), &head, b"RIFFdata").0, 201);
    let sent = dir.path().join("DECKARD/From Desktop/Users/a/k.wav");
    assert_eq!(std::fs::read(&sent).unwrap(), b"RIFFdata");
    let modified = std::fs::metadata(&sent).unwrap().modified().unwrap();
    assert_eq!(modified.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs(), 1_700_000_000);
    assert_eq!(ask(f.port(), &format!("PUT /_deckard/files/../x HTTP/1.1\r\nAuthorization: Bearer {token}"), b"x").0, 404);
}

#[test]
fn the_free_space_and_a_rescan() {
    let dir = tempfile::tempdir().unwrap();
    let (f, token) = paired(dir.path());
    let auth = format!("Authorization: Bearer {token}");
    let (status, body) = ask(f.port(), &format!("GET /_deckard/space HTTP/1.1\r\n{auth}"), b"");
    assert_eq!(status, 200);
    let space = json(&body);
    assert!(space["total"].as_u64().unwrap() >= space["free"].as_u64().unwrap());
    assert!(space["total"].as_u64().unwrap() > 0);
    assert_eq!(ask(f.port(), &format!("POST /_deckard/rescan HTTP/1.1\r\n{auth}"), b"").0, 202);
    assert!(f.sync().lock().unwrap().take_rescan());
}

#[test]
fn hello_names_the_project_open_to_a_paired_desktop() {
    let dir = tempfile::tempdir().unwrap();
    let (f, token) = paired(dir.path());
    f.sync().lock().unwrap().set_open(Some("Native Instruments/Maschine 3/Projects/Tape.mxprj".into()));
    let (_, hello) = ask(f.port(), "GET /_deckard/hello HTTP/1.1", b"");
    assert!(json(&hello)["open"].is_null(), "not to anyone: {hello}");
    let (_, hello) = ask(f.port(), &format!("GET /_deckard/hello HTTP/1.1\r\nAuthorization: Bearer {token}"), b"");
    assert_eq!(json(&hello)["open"], "Native Instruments/Maschine 3/Projects/Tape.mxprj");
}

#[test]
fn forgotten_and_files_off_the_server_stops() {
    let dir = tempfile::tempdir().unwrap();
    let (mut f, _) = paired(dir.path());
    f.sync().lock().unwrap().forget();
    f.refresh();
    assert_eq!(f.port(), 0);
}

#[test]
fn a_folders_subfolders_are_named() {
    let dir = tempfile::tempdir().unwrap();
    for d in ["Native Instruments/Deep Matter/Samples", "Native Instruments/Maschine 3", "Native Instruments/.Trash"] {
        std::fs::create_dir_all(dir.path().join(d)).unwrap();
    }
    std::fs::write(dir.path().join("Native Instruments/readme.txt"), b"x").unwrap();
    let (f, token) = paired(dir.path());
    let auth = format!("Authorization: Bearer {token}");
    let (status, body) = ask(f.port(), &format!("GET /_deckard/folders/Native%20Instruments HTTP/1.1\r\n{auth}"), b"");
    assert_eq!(status, 200, "{body}");
    assert_eq!(json(&body)["folders"], serde_json::json!(["Deep Matter", "Maschine 3"]), "sorted, not hidden ones nor files");
    let (status, body) = ask(f.port(), &format!("GET /_deckard/folders/Nowhere HTTP/1.1\r\n{auth}"), b"");
    assert_eq!((status, json(&body)["folders"].as_array().unwrap().len()), (200, 0));
    let (status, _) = ask(f.port(), "GET /_deckard/folders/Native%20Instruments HTTP/1.1", b"");
    assert_eq!(status, 401);
}

/// Wrong guesses count from one code to the next, so asking for new codes is no way to go
/// on guessing: after five, pairing waits a quarter of an hour.
#[test]
fn new_codes_give_no_more_guesses() {
    let mut s = SyncState::default();
    let now = Instant::now();
    let (mut guessed, mut at) = (0, now);
    for _ in 0..20 {
        s.ask_code(at);
        for _ in 0..3 {
            if s.code_showing(at).is_some() {
                assert_eq!(s.redeem("not it", "Guess", at), None);
                guessed += 1;
            }
        }
        at += Duration::from_secs(1);
    }
    assert_eq!(guessed, 5);
    let later = now + Duration::from_secs(16 * 60);
    s.ask_code(later);
    let code = s.code_showing(later).expect("a code again").to_string();
    assert!(s.redeem(&code, "Studio Mac", later).is_some());
}

/// Asking again while a code is showing doesn't take it away from who's typing it.
#[test]
fn asking_again_keeps_the_code_showing() {
    let mut s = SyncState::default();
    let now = Instant::now();
    s.ask_code(now);
    let code = s.code_showing(now).unwrap().to_string();
    let soon = now + Duration::from_secs(30);
    s.ask_code(soon);
    assert_eq!(s.code_showing(soon), Some(code.as_str()));
}

/// The project open on the Maschine+ (opened before the sync or during it) isn't replaced:
/// its next save would put back what it replaced, over the desktop's.
#[test]
fn the_project_open_on_the_maschine_isnt_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let (f, token) = paired(dir.path());
    let tape = dir.path().join("Native Instruments/Maschine 3/Projects/Tape.mxprj");
    std::fs::create_dir_all(tape.parent().unwrap()).unwrap();
    std::fs::write(&tape, b"on the Maschine+").unwrap();
    f.sync().lock().unwrap().set_open(Some("Native Instruments/Maschine 3/Projects/Tape.mxprj".into()));
    let put = |path: &str| format!("PUT /_deckard/files/{path} HTTP/1.1\r\nAuthorization: Bearer {token}");
    let (status, why) = ask(f.port(), &put("Native%20Instruments/Maschine%203/Projects/Tape.mxprj"), b"from the desktop");
    assert_eq!(status, 409, "{why}");
    assert_eq!(std::fs::read(&tape).unwrap(), b"on the Maschine+");
    assert_eq!(std::fs::read_dir(tape.parent().unwrap()).unwrap().count(), 1, "nothing left beside it");
    assert_eq!(ask(f.port(), &put("Native%20Instruments/Maschine%203/Projects/Other.mxprj"), b"x").0, 201);
}

/// While a desktop sends or fetches files, the controller says so; looking doesn't count,
/// and a pairing code comes first.
#[test]
fn a_desktop_sending_shows_it_is_syncing() {
    let dir = tempfile::tempdir().unwrap();
    let (f, token) = paired(dir.path());
    let auth = format!("Authorization: Bearer {token}");
    ask(f.port(), &format!("GET /_deckard/list/DECKARD HTTP/1.1\r\n{auth}"), b"");
    assert_eq!(f.sync().lock().unwrap().notice(Instant::now()), None, "only looking");
    ask(f.port(), &format!("PUT /_deckard/files/DECKARD/a.wav HTTP/1.1\r\n{auth}"), b"RIFF");
    let now = Instant::now();
    let mut s = f.sync().lock().unwrap();
    assert_eq!(s.notice(now).as_deref(), Some("Syncing with Studio Mac"));
    assert_eq!(s.notice(now + Duration::from_secs(6)), None, "a while after the last file");
    let code = s.ask_code(now).unwrap();
    assert_eq!(s.notice(now), Some(format!("Pairing code {code}")));
}
