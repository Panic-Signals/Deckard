//! Many small files sent to the Maschine+ in one request.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Instant, SystemTime};

use crate::file_server::FileServer;
use crate::sync_batch::entry;

fn paired(root: &std::path::Path) -> (FileServer, String) {
    let mut f = FileServer::with(root.to_path_buf(), vec![0]);
    let token = {
        let mut s = f.sync().lock().unwrap();
        let code = s.ask_code(Instant::now()).unwrap();
        s.redeem(&code, "Studio Mac", Instant::now()).unwrap()
    };
    f.refresh();
    (f, token)
}

fn post(port: u16, token: &str, body: &[u8]) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let head =
        format!("POST /_deckard/batch HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n", body.len());
    s.write_all(head.as_bytes()).unwrap();
    s.write_all(body).unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).unwrap();
    let text = String::from_utf8_lossy(&out).into_owned();
    let status = text.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (status, text.split_once("\r\n\r\n").map_or(String::new(), |(_, b)| b.to_string()))
}

fn every_file(dir: &std::path::Path) -> Vec<String> {
    // (By `/` on every system: Windows' own is `\\`.)
    let mut out: Vec<String> = walk(dir)
        .iter()
        .map(|p| p.strip_prefix(dir).unwrap().components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
        .collect();
    out.sort();
    out
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_type().unwrap().is_dir() { out.extend(walk(&e.path())) } else { out.push(e.path()) }
    }
    out
}

#[test]
fn a_batch_writes_its_files_with_their_times() {
    let dir = tempfile::tempdir().unwrap();
    let (f, token) = paired(dir.path());
    let mut body = Vec::new();
    body.extend(entry("DECKARD/From Desktop/a/1.wav", 1_700_000_000, b"RIFF1"));
    body.extend(entry("../outside.wav", 1_700_000_000, b"nope"));
    body.extend(entry("DECKARD/From Desktop/a/b/2.wav", 1_700_000_001, b""));
    let (status, reply) = post(f.port(), &token, &body);
    assert_eq!(status, 200, "{reply}");
    let v: serde_json::Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(v["failed"].as_array().unwrap().len(), 1, "{reply}");
    assert_eq!(v["failed"][0][0], 1);
    assert_eq!(every_file(dir.path()), ["DECKARD/From Desktop/a/1.wav", "DECKARD/From Desktop/a/b/2.wav"]);
    assert_eq!(std::fs::read(dir.path().join("DECKARD/From Desktop/a/1.wav")).unwrap(), b"RIFF1");
    let m = std::fs::metadata(dir.path().join("DECKARD/From Desktop/a/b/2.wav")).unwrap().modified().unwrap();
    assert_eq!(m.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs(), 1_700_000_001);
}

#[test]
fn a_batch_cut_short_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (f, token) = paired(dir.path());
    let mut body = entry("DECKARD/1.wav", 1, b"RIFF1");
    let cut = entry("DECKARD/2.wav", 1, b"RIFF2-longer");
    body.extend(&cut[..cut.len() - 3]);
    assert_eq!(post(f.port(), &token, &body).0, 400);
    assert_eq!(every_file(dir.path()), Vec::<String>::new());
}

#[test]
fn a_batch_needs_the_token() {
    let dir = tempfile::tempdir().unwrap();
    let (f, _) = paired(dir.path());
    assert_eq!(post(f.port(), "nope", &entry("DECKARD/1.wav", 1, b"x")).0, 401);
    assert!(every_file(dir.path()).is_empty());
}
