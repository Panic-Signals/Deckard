//! `DECKARD_REPAINT_LOG`: why the UI runs as many frames as it does. Off unless the
//! variable is set (to a file, or to `1` for `deckard-repaint.log` in the working folder);
//! when off, each call is one check of a flag.
//!
//! Once a second it appends one line: how many passes ran (and how many with the window
//! hidden), how many followed an immediate repaint request, how many brought input (by
//! kind), and the code that asked for repaints, most often first. egui records the file
//! and line of every `request_repaint`/`request_repaint_after` call, from any thread
//! (`Context::repaint_causes`), whatever delay it asked for.

use eframe::egui;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Write;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How many callers each line names.
const TOP: usize = 10;

fn path() -> Option<&'static str> {
    static PATH: OnceLock<Option<String>> = OnceLock::new();
    PATH.get_or_init(|| {
        let v = std::env::var("DECKARD_REPAINT_LOG").ok()?;
        let v = v.trim();
        Some(if v.is_empty() || v == "1" { "deckard-repaint.log".to_string() } else { v.to_string() })
    })
    .as_deref()
}

#[derive(Default)]
pub(crate) struct Tally {
    pub passes: u32,
    pub hidden: u32,
    pub immediate: u32,
    pub with_input: u32,
    pub inputs: HashMap<String, u32>,
    pub causes: HashMap<String, u32>,
}

impl Tally {
    /// Count one pass's input events, by kind (`PointerMoved`, `Key`, …).
    pub fn input(&mut self, events: &[egui::Event]) {
        if events.is_empty() {
            return;
        }
        self.with_input += 1;
        for e in events {
            *self.inputs.entry(kind(e)).or_default() += 1;
        }
    }

    /// Count one pass, with the repaint requests that led to it.
    pub fn pass(&mut self, hidden: bool, immediate: bool, causes: &[egui::RepaintCause]) {
        self.passes += 1;
        self.hidden += u32::from(hidden);
        self.immediate += u32::from(immediate);
        for c in causes {
            let at = if c.reason.is_empty() { format!("{}:{}", c.file, c.line) } else { format!("{}:{} {}", c.file, c.line, c.reason) };
            *self.causes.entry(at).or_default() += 1;
        }
    }

    /// The line for the time `over`, most frequent first.
    pub fn line(&self, over: Duration) -> String {
        let secs = over.as_secs_f64().max(0.001);
        let mut s = format!(
            "{:.0} passes/s ({} in {:.2} s: {} hidden, {} after an immediate request, {} with input",
            f64::from(self.passes) / secs,
            self.passes,
            secs,
            self.hidden,
            self.immediate,
            self.with_input
        );
        if !self.inputs.is_empty() {
            s.push_str(": ");
            s.push_str(&top(&self.inputs, TOP));
        }
        s.push_str(")");
        if !self.causes.is_empty() {
            s.push_str("; asked by ");
            s.push_str(&top(&self.causes, TOP));
        }
        s
    }
}

fn top(counts: &HashMap<String, u32>, n: usize) -> String {
    let mut v: Vec<_> = counts.iter().collect();
    v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let more = v.len().saturating_sub(n);
    let mut s = v.iter().take(n).map(|(k, c)| format!("{k} x{c}")).collect::<Vec<_>>().join(", ");
    if more > 0 {
        s.push_str(&format!(", {more} more"));
    }
    s
}

/// An event's variant name: `PointerMoved(..)` → `PointerMoved`.
fn kind(e: &egui::Event) -> String {
    let d = format!("{e:?}");
    d.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("?").to_string()
}

struct Log {
    since: Instant,
    tally: Tally,
}

thread_local! {
    static LOG: RefCell<Option<Log>> = const { RefCell::new(None) };
}

fn with(f: impl FnOnce(&mut Tally)) {
    if path().is_none() {
        return;
    }
    LOG.with(|l| {
        let mut l = l.borrow_mut();
        let log = l.get_or_insert_with(|| Log { since: Instant::now(), tally: Tally::default() });
        f(&mut log.tally);
    });
}

/// From `raw_input_hook`: the input this pass brings.
pub(crate) fn input(raw: &egui::RawInput) {
    with(|t| t.input(&raw.events));
}

/// From `logic`, which runs every pass, shown or hidden: count it, and write a line each second.
pub(crate) fn pass(ctx: &egui::Context) {
    let Some(path) = path() else { return };
    let hidden = ctx.input(|i| i.viewport().visible()) == Some(false);
    let immediate = ctx.requested_repaint_last_pass();
    let causes = ctx.repaint_causes();
    with(|t| t.pass(hidden, immediate, &causes));
    LOG.with(|l| {
        let mut l = l.borrow_mut();
        let Some(log) = l.as_mut() else { return };
        let over = log.since.elapsed();
        if over < Duration::from_secs(1) {
            return;
        }
        let line = format!("{} {}\n", clock(), log.tally.line(over));
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = f.write_all(line.as_bytes());
        }
        *log = Log { since: Instant::now(), tally: Tally::default() };
    });
}

/// UTC time of day, to the millisecond (as the glitch log writes it).
fn clock() -> String {
    let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let s = t.as_secs() % 86_400;
    format!("{:02}:{:02}:{:02}.{:03}", s / 3600, s / 60 % 60, s % 60, t.subsec_millis())
}
