//! Try app capture from a terminal.
//!
//!   cargo run -p deckard-app-capture --example capture -- list
//!   cargo run -p deckard-app-capture --example capture -- all 3
//!   cargo run -p deckard-app-capture --example capture -- <app id> 3
//!
//! An app id is what `list` prints first: a bundle ID on macOS (`com.spotify.client`),
//! the executable's name without `.exe`, lowercased, on Windows (`spotify`, `msedge`),
//! the stream's `application.name` on Linux (`Firefox`, `spotify`; quote one with
//! spaces: `"Google Chrome"`).

use deckard_app_capture::{AppId, Target, apps, open};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("list") => match apps() {
            Ok(list) => {
                for app in list {
                    println!("{}\t{}{}", app.id.0, app.name, if app.live { "\t(playing)" } else { "" });
                }
            }
            Err(e) => fail(&e),
        },
        Some(which) => {
            let secs: f64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(3.0);
            let target = if which == "all" { Target::All } else { Target::App(AppId(which.into())) };
            capture(&target, secs);
        }
    }
}

/// Frames received and the peak of each channel.
#[derive(Default)]
struct Tally {
    samples: usize,
    peaks: Vec<f32>,
}

fn capture(target: &Target, secs: f64) {
    let tally = Arc::new(Mutex::new(Tally::default()));
    let channels = Arc::new(Mutex::new(2usize));
    let (sink, ch) = (tally.clone(), channels.clone());
    let data = move |d: &[f32]| {
        let n = (*ch.lock().unwrap()).max(1);
        let mut t = sink.lock().unwrap();
        t.peaks.resize(n, 0.0);
        for (i, s) in d.iter().enumerate() {
            let p = &mut t.peaks[i % n];
            *p = p.max(s.abs());
        }
        t.samples += d.len();
    };
    let (stream, format) = match open(target, data, |e| eprintln!("error: {e}")) {
        Ok(opened) => opened,
        Err(e) => fail(&e),
    };
    *channels.lock().unwrap() = format.channels;
    println!("format: {} Hz, {} channels", format.rate, format.channels);
    std::thread::sleep(Duration::from_secs_f64(secs));
    drop(stream);
    let t = tally.lock().unwrap();
    let frames = t.samples / format.channels.max(1);
    println!("frames: {frames} ({:.2} s)", frames as f64 / f64::from(format.rate.max(1)));
    let peaks: Vec<String> = t.peaks.iter().map(|p| format!("{p:.4}")).collect();
    println!("peak per channel: [{}]", peaks.join(", "));
}

fn fail(e: &str) -> ! {
    eprintln!("{e}");
    std::process::exit(1)
}
