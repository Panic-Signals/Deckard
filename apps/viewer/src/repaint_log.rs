//! Why the UI runs as many frames as it does, and a watchdog for when it spins.
//!
//! With vsync off, a repaint asked for at once, every frame, runs the UI as fast as the
//! CPU allows (hundreds of frames a second, 2026-12-07: the browser re-centring a row it
//! couldn't). The watchdog is always on and nearly free (a few counters a pass): after
//! [`SPIN_SECONDS`] seconds running at least [`SPIN_RATE`] immediate repaints a second
//! with next to no input, it raises an alarm the window shows (as a script error is shown)
//! naming the code asking, and writes when the spin starts and ends to the log.
//!
//! `DECKARD_REPAINT_LOG` (a file, or `1` for `deckard-repaint.log` in the working folder)
//! also writes one line every second: how many passes ran (and how many with the window
//! hidden), how many followed an immediate repaint request, how many brought input (by
//! kind), and the code that asked for repaints, most often first. egui records the file and
//! line of every `request_repaint`/`request_repaint_after` call, from any thread
//! (`Context::repaint_causes`), whatever delay it asked for.

use eframe::egui;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How many callers each line names.
const TOP: usize = 10;
/// Immediate repaints a second (without input) that count as spinning: twice the paced rate.
pub(crate) const SPIN_RATE: f64 = 120.0;
/// Input events a second below which a second counts as quiet (egui repaints after input).
const QUIET_INPUT: u32 = 5;
/// Seconds of spinning before the alarm, and of calm before it clears.
pub(crate) const SPIN_SECONDS: u32 = 3;

type Caller = (&'static str, u32);

/// Where the per-second lines go, when asked for.
fn verbose_path() -> Option<&'static str> {
    static PATH: OnceLock<Option<String>> = OnceLock::new();
    PATH.get_or_init(|| {
        let v = std::env::var("DECKARD_REPAINT_LOG").ok()?;
        let v = v.trim();
        Some(if v.is_empty() || v == "1" { "deckard-repaint.log".to_string() } else { v.to_string() })
    })
    .as_deref()
}

/// Where spins are written: the verbose log if there is one.
fn spin_path() -> &'static str {
    verbose_path().unwrap_or("deckard-repaint.log")
}

/// One second's passes.
#[derive(Default)]
pub(crate) struct Tally {
    pub passes: u32,
    pub hidden: u32,
    pub immediate: u32,
    pub with_input: u32,
    /// Input events, by kind (only kept for the verbose log).
    pub inputs: HashMap<String, u32>,
    pub causes: HashMap<Caller, u32>,
}

impl Tally {
    /// Count one pass's input events (by kind when `kinds`: `PointerMoved`, `Key`, …).
    pub fn input(&mut self, events: &[egui::Event], kinds: bool) {
        if events.is_empty() {
            return;
        }
        self.with_input += 1;
        if kinds {
            for e in events {
                *self.inputs.entry(kind(e)).or_default() += 1;
            }
        }
    }

    /// Count one pass, with the repaint requests that led to it.
    pub fn pass(&mut self, hidden: bool, immediate: bool, causes: &[egui::RepaintCause]) {
        self.passes += 1;
        self.hidden += u32::from(hidden);
        self.immediate += u32::from(immediate);
        for c in causes {
            *self.causes.entry((c.file, c.line)).or_default() += 1;
        }
    }

    /// The verbose line for the time `over`, most frequent first.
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
            s.push_str(&top(self.inputs.iter().map(|(k, c)| (k.clone(), *c)), TOP));
        }
        s.push(')');
        if !self.causes.is_empty() {
            s.push_str("; asked by ");
            s.push_str(&top(self.causes.iter().map(|(&(f, l), c)| (format!("{f}:{l}"), *c)), TOP));
        }
        s
    }
}

fn top(counts: impl Iterator<Item = (String, u32)>, n: usize) -> String {
    let mut v: Vec<_> = counts.collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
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

/// A caller as the alarm names it: `layout\browser.rs:317`, or `egui scroll_area.rs:1161`
/// for a library's.
pub(crate) fn short(file: &str, line: u32) -> String {
    let parts: Vec<&str> = file.split(['/', '\\']).collect();
    let name = parts.last().copied().unwrap_or(file);
    if let Some(i) = parts.iter().position(|p| p.starts_with("index.crates.io")) {
        let krate = parts.get(i + 1).map_or("", |c| c.rsplit_once('-').map_or(*c, |(n, _)| n));
        return format!("{krate} {name}:{line}");
    }
    match parts.iter().position(|p| *p == "src") {
        Some(i) => format!("{}:{line}", parts[i + 1..].join("\\")),
        None => format!("{name}:{line}"),
    }
}

/// What the watchdog says at the end of a second.
#[derive(Debug, PartialEq)]
pub(crate) enum Spin {
    Started(String),
    Ended(u32),
    None,
}

/// The spin watchdog, fed one [`Tally`] a second.
#[derive(Default)]
pub(crate) struct Watch {
    spinning_for: u32,
    calm_for: u32,
    /// Callers asking every pass while calm (the UI's own pacing), named last.
    pacers: HashSet<Caller>,
    alarm: Option<String>,
    alarm_secs: u32,
}

impl Watch {
    pub fn alarm(&self) -> Option<&str> {
        self.alarm.as_deref()
    }

    pub fn second(&mut self, t: &Tally, over: Duration) -> Spin {
        let secs = over.as_secs_f64().max(0.001);
        let rate = f64::from(t.immediate) / secs;
        let spinning = rate >= SPIN_RATE && f64::from(t.with_input) / secs <= f64::from(QUIET_INPUT);
        if spinning {
            self.spinning_for += 1;
            self.calm_for = 0;
        } else {
            self.calm_for += 1;
            self.spinning_for = 0;
            if t.passes >= 30 {
                self.pacers = t.causes.iter().filter(|(_, n)| **n * 5 >= t.passes * 4).map(|(c, _)| *c).collect();
            }
        }
        if self.alarm.is_some() {
            if self.calm_for >= SPIN_SECONDS {
                self.alarm = None;
                return Spin::Ended(self.alarm_secs);
            }
            if spinning {
                self.alarm_secs += 1;
                self.alarm = Some(self.text(t, rate));
            }
            return Spin::None;
        }
        if self.spinning_for >= SPIN_SECONDS {
            self.alarm_secs = self.spinning_for;
            let text = self.text(t, rate);
            self.alarm = Some(text.clone());
            return Spin::Started(text);
        }
        Spin::None
    }

    /// The callers that aren't the UI's own pacing first, most often first.
    fn text(&self, t: &Tally, rate: f64) -> String {
        let mut v: Vec<_> = t.causes.iter().collect();
        v.sort_by(|a, b| self.pacers.contains(a.0).cmp(&self.pacers.contains(b.0)).then(b.1.cmp(a.1)).then(a.0.cmp(b.0)));
        let names: Vec<String> = v.iter().take(3).map(|((f, l), _)| short(f, *l)).collect();
        format!(
            "The window is redrawing {rate:.0} times a second with no input, asked by {} (see deckard-repaint.log)",
            if names.is_empty() { "nothing egui recorded".into() } else { names.join(", ") }
        )
    }
}

struct Log {
    since: Instant,
    tally: Tally,
    watch: Watch,
}

thread_local! {
    static LOG: RefCell<Option<Log>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Log) -> R) -> R {
    LOG.with(|l| f(l.borrow_mut().get_or_insert_with(|| Log { since: Instant::now(), tally: Tally::default(), watch: Watch::default() })))
}

/// From `raw_input_hook`: the input this pass brings.
pub(crate) fn input(raw: &egui::RawInput) {
    if cfg!(test) {
        return; // (Tests run passes back to back: no alarms, no log files.)
    }
    with(|l| l.tally.input(&raw.events, verbose_path().is_some()));
}

/// While the UI spins: what to show (as a script error is shown).
pub(crate) fn alarm() -> Option<String> {
    with(|l| l.watch.alarm().map(str::to_string))
}

/// From `logic`, which runs every pass, shown or hidden: count it, and once a second
/// watch for a spin (and write the verbose line, when asked for).
pub(crate) fn pass(ctx: &egui::Context) {
    if cfg!(test) {
        return;
    }
    let hidden = ctx.input(|i| i.viewport().visible()) == Some(false);
    let immediate = ctx.requested_repaint_last_pass();
    let causes = ctx.repaint_causes();
    with(|log| {
        log.tally.pass(hidden, immediate, &causes);
        let over = log.since.elapsed();
        if over < Duration::from_secs(1) {
            return;
        }
        if let Some(path) = verbose_path() {
            append(path, &log.tally.line(over));
        }
        match log.watch.second(&log.tally, over) {
            Spin::Started(text) => append(spin_path(), &format!("SPIN started: {} ({})", text, log.tally.line(over))),
            Spin::Ended(secs) => append(spin_path(), &format!("SPIN ended after {secs} s")),
            Spin::None => {}
        }
        log.since = Instant::now();
        log.tally = Tally::default();
    });
}

fn append(path: &str, line: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{} {line}", clock());
    }
}

/// UTC time of day, to the millisecond (as the glitch log writes it).
fn clock() -> String {
    let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let s = t.as_secs() % 86_400;
    format!("{:02}:{:02}:{:02}.{:03}", s / 3600, s / 60 % 60, s % 60, t.subsec_millis())
}
