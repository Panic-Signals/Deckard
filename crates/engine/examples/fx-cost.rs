//! What a project's effects cost: the whole project rendered (scene 1, looping) and
//! timed, then each of its internal effects alone, with its saved parameters, on ten
//! seconds of noise. Prints microseconds a block and the share of the block's real
//! time (100% = one core's whole budget). Without a project, every effect at its
//! defaults.
//!
//! ```text
//! cargo run --release -p deckard-engine --example fx-cost -- [project.mxprj] [--buffer FRAMES] [--scene N] [--ftz]
//! ```

use deckard_engine::{Engine, Mode, SampleCache, fx};
use deckard_model::{Project, SlotInfo};
use std::path::Path;
use std::time::Instant;

const ALL: &[&str] = &[
    "PlateReverb",
    "Iceverb",
    "Reverb",
    "Metaverb",
    "Reflex",
    "BeatDelay",
    "GrainDelay",
    "GrainStretch",
    "Flanger",
    "Chorus",
    "Phaser",
    "FreqShifter",
    "FM",
    "LoFi",
    "Saturator",
    "Limiter",
    "Maximizer",
    "Compressor",
    "Gate",
    "Filter",
    "EQ",
    "Resochord",
    "PerformanceFX",
];

const SR: f64 = 48_000.0;

fn arg<T: std::str::FromStr>(args: &[String], name: &str) -> Option<T> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok())
}

fn load(path: &str) -> Project {
    let bytes = std::fs::read(path).expect("read the project");
    let root = mxprj::Project::parse(&bytes)
        .map_err(|e| e.to_string())
        .and_then(|p| p.decode(&mxprj::types::Types::new()).map_err(|(e, at)| format!("{e} in {at}")))
        .expect("decode the project");
    Project::from_decoded(root)
}

/// Times `e` on ten seconds of noise (sound, then silence for its tail), and prints a
/// checksum of what it output (to see a faster version sounds the same, bit for bit).
fn time(label: &str, e: &mut dyn fx::Effect, buffer: usize) {
    let blocks = (SR * 10.0 / buffer as f64) as usize;
    let mut seed = 0x1234_5678u32;
    let mut noise = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed as f32 / u32::MAX as f32 - 0.5) * 0.5
    };
    e.set_tempo(120.0);
    let (mut l, mut r) = (vec![0f32; buffer], vec![0f32; buffer]);
    let mut worst = 0f64;
    let mut sum = 0xcbf2_9ce4_8422_2325u64;
    let t = Instant::now();
    for b in 0..blocks {
        let on = b < blocks / 2;
        for i in 0..buffer {
            l[i] = if on { noise() } else { 0.0 };
            r[i] = if on { noise() } else { 0.0 };
        }
        e.set_transport(Some(b as f64 * buffer as f64 / SR * 2.0));
        let tb = Instant::now();
        e.process(&mut l, &mut r);
        worst = worst.max(tb.elapsed().as_secs_f64());
        for x in l.iter().chain(&r) {
            sum = (sum ^ x.to_bits() as u64).wrapping_mul(0x100_0000_01b3);
        }
    }
    report(label, t.elapsed().as_secs_f64() / blocks as f64, worst, buffer);
    println!("{:>32}  output {sum:016x}", "");
}

fn report(label: &str, per: f64, worst: f64, buffer: usize) {
    let budget = buffer as f64 / SR;
    println!(
        "{label:>32}: {:8.1} us a block, {:5.1}% of real time, worst block {:5.1}%",
        per * 1e6,
        per / budget * 100.0,
        worst / budget * 100.0
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let buffer: usize = arg(&args, "--buffer").unwrap_or(256);
    // As the app's audio threads run (`--ftz`): denormals off.
    if args.iter().any(|a| a == "--ftz") {
        deckard_engine::denormals::flush_to_zero();
    }
    println!("{buffer}-frame blocks at 48 kHz; budget {:.0} us a block", buffer as f64 / SR * 1e6);
    let Some(path) = args.first().filter(|a| !a.starts_with("--")) else {
        for m in ALL {
            time(m, &mut *fx::make(m, &[], SR).unwrap(), buffer);
        }
        return;
    };
    let project = load(path);
    let scene: usize = arg(&args, "--scene").unwrap_or(0);
    let mut cache = SampleCache::default();
    let (mut engine, report_) = Engine::new(&project, Some(Path::new(path)), SR as u32, Mode::Scene(scene), &mut cache);
    println!("{} plug-ins, {} failed", report_.plugins.len(), report_.plugin_errors.len());
    for e in &report_.plugin_errors {
        println!("    {e:?}");
    }
    let blocks = (SR * 20.0 / buffer as f64) as usize;
    let mut out = vec![0f32; 2 * buffer];
    let mut worst = 0f64;
    let t = Instant::now();
    for _ in 0..blocks {
        let tb = Instant::now();
        engine.process(&mut out);
        worst = worst.max(tb.elapsed().as_secs_f64());
    }
    report("whole project (scene)", t.elapsed().as_secs_f64() / blocks as f64, worst, buffer);

    let mut slots: Vec<(String, &SlotInfo)> = Vec::new();
    for s in &project.master_slots {
        slots.push(("master".into(), s));
    }
    for g in &project.groups {
        for s in &g.slots {
            slots.push((format!("group {}", g.name), s));
        }
        for (i, snd) in g.sounds.iter().enumerate() {
            for s in &snd.slots {
                slots.push((format!("{} {}", g.name, i + 1), s));
            }
        }
    }
    for (at, s) in slots {
        if !s.active {
            continue;
        }
        if let Some(mut e) = fx::make(&s.module, &s.params, SR) {
            time(&format!("{} ({at})", s.module), &mut *e, buffer);
        }
    }
}
