use super::batch::{Outgoing, groups};
use super::card::*;
use crate::file_server::FileServer;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Instant;

fn out(name: &str, size: u64) -> Outgoing {
    Outgoing { from: PathBuf::from(name), path: name.into(), modified: 1, size }
}

#[test]
fn small_files_go_together_and_large_ones_alone() {
    let mut files: Vec<Outgoing> = (0..600).map(|i| out(&format!("{i}.wav"), 1068)).collect();
    files.push(out("big.wav", 50 << 20));
    let g = groups(files);
    let mut sizes: Vec<usize> = g.iter().map(Vec::len).collect();
    sizes.sort();
    assert_eq!(sizes, [1, 88, 256, 256]);
    assert!(g.iter().any(|g| g.len() == 1 && g[0].path == "big.wav"), "a large one alone");
    let heavy = groups((0..40).map(|i| out(&format!("{i}.wav"), 900 << 10)).collect());
    assert!(heavy.iter().all(|g| g.iter().map(|o| o.size).sum::<u64>() <= 64 << 20), "64 MB at most");
}

/// Samples of a few MB go together too: each sent alone, the network waited on the
/// Maschine+'s stick saving it before the next could come (8.8 MB/s against 12.4).
#[test]
fn files_of_a_few_megabytes_go_together() {
    let g = groups((0..30).map(|i| out(&format!("{i}.wav"), 5 << 20)).collect());
    let sizes: Vec<usize> = g.iter().map(Vec::len).collect();
    assert_eq!(sizes, [12, 12, 6]);
    assert!(groups(vec![out("a.wav", 20 << 20), out("b.wav", 20 << 20)]).iter().all(|g| g.len() == 1), "large ones alone");
}

fn sources(n: usize) -> (tempfile::TempDir, Vec<Outgoing>) {
    let here = tempfile::tempdir().unwrap();
    let files = (0..n)
        .map(|i| {
            let from = here.path().join(format!("{i}.wav"));
            std::fs::write(&from, format!("RIFF{i}")).unwrap();
            Outgoing {
                size: std::fs::metadata(&from).unwrap().len(),
                from,
                path: format!("DECKARD/From Desktop/w/{i}.wav"),
                modified: 1_700_000_000,
            }
        })
        .collect();
    (here, files)
}

#[test]
fn a_maschine_takes_a_batch_in_one_request() {
    let root = tempfile::tempdir().unwrap();
    let mut f = FileServer::with(root.path().to_path_buf(), vec![0]);
    let token = {
        let mut s = f.sync().lock().unwrap();
        let code = s.ask_code(Instant::now()).unwrap();
        s.redeem(&code, "Studio Mac", Instant::now()).unwrap()
    };
    f.refresh();
    let (_here, mut files) = sources(3);
    files.push(Outgoing { from: PathBuf::from("/nowhere/gone.wav"), path: "DECKARD/gone.wav".into(), modified: 1, size: 3 });
    let t = Tally::default();
    let r = Wifi::new(&format!("127.0.0.1:{}", f.port()), &token).send_many(&files, &t);
    assert_eq!(r.iter().filter(|r| r.is_ok()).count(), 3, "{r:?}");
    assert!(r[3].as_ref().is_err_and(|e| e.contains("gone.wav")), "{r:?}");
    assert_eq!(std::fs::read(root.path().join("DECKARD/From Desktop/w/2.wav")).unwrap(), b"RIFF2");
    assert_eq!(t.bytes.load(Ordering::Relaxed), 15, "counted");
}

/// An older DECKARD on the Maschine+ doesn't know batches: one file at a time, as before.
#[test]
fn an_older_maschine_takes_them_one_at_a_time() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = l.local_addr().unwrap().to_string();
    let seen = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for s in l.incoming().take(4) {
            let mut s = s.unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut first = String::new();
            r.read_line(&mut first).unwrap();
            let mut length = 0;
            loop {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0; length];
            r.read_exact(&mut body).unwrap();
            let status = if first.starts_with("POST") { "404 Not Found" } else { "201 Created" };
            write!(s, "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            seen.push(first.split(' ').take(2).collect::<Vec<_>>().join(" "));
        }
        seen
    });
    let (_here, files) = sources(3);
    let r = Wifi::new(&address, "t").send_many(&files, &Tally::default());
    assert!(r.iter().all(Result::is_ok), "{r:?}");
    let seen = seen.join().unwrap();
    assert_eq!(seen[0], "POST /_deckard/batch");
    assert!(seen[1..].iter().all(|s| s.starts_with("PUT /_deckard/files/")), "{seen:?}");
}
