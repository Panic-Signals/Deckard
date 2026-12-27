//! Validate synthetic racks on the main thread in the default test run.
//! Set DECKARD_TEST_NI_LIBRARIES to the parent of the Monark and Prism folders
//! and DECKARD_TEST_REAKTOR_VST3 to the installed Reaktor 6 VST3 bundle.
//! To check a Blocks Primes Rack instead, set DECKARD_TEST_REAKTOR_RACK to its NKSR file.
//! With the referenced Blocks hidden from a disposable plug-in host, set DECKARD_TEST_REAKTOR_MISSING_BLOCKS too.
use deckard_ni_content::metadata::{ContentKind, read_content, read_reaktor_ensemble, reaktor_saved_selector};
use deckard_plugins::{Host, Slot, Transport, Why, module, nks, scan};
use std::path::{Path, PathBuf};
use std::process::Command;

const CASES: &[(&str, &str, bool)] = &[
    ("Monark/Monark.ens", "Bass Sting", false),
    ("Monark/Monark.ens", "Tawlk", false),
    ("Prism/Prism.rkplr", "Staring at the Sun", false),
    ("Prism/Prism FX.rkplr", "Jacobs Ladder", true),
];

fn main() {
    if let Some(rack) = std::env::var_os("DECKARD_TEST_REAKTOR_RACK") {
        let bundle = std::env::var_os("DECKARD_TEST_REAKTOR_VST3").expect("set DECKARD_TEST_REAKTOR_VST3");
        verify_rack(Path::new(&rack), Path::new(&bundle));
        deckard_plugins::exit(0);
    }
    let Some(root) = std::env::var_os("DECKARD_TEST_NI_LIBRARIES") else {
        verify_rack_rejection();
        println!("Licensed Reaktor recall skipped (DECKARD_TEST_NI_LIBRARIES unset)");
        return;
    };
    let bundle = std::env::var_os("DECKARD_TEST_REAKTOR_VST3").expect("set DECKARD_TEST_REAKTOR_VST3");
    if let Ok(name) = std::env::var("DECKARD_REAKTOR_TEST_CASE") {
        let &(file, _, effect) = CASES.iter().find(|(_, preset, _)| *preset == name).expect("known test preset");
        verify(&Path::new(&root).join(file), &name, effect, Path::new(&bundle));
        deckard_plugins::exit(0);
    }
    // A separate main thread and plug-in host for each independent restore.
    for (_, name, _) in CASES {
        let status = Command::new(std::env::current_exe().unwrap()).env("DECKARD_REAKTOR_TEST_CASE", name).status().unwrap();
        assert!(status.success(), "{name}: {status}");
    }
}

struct RackFixtures(PathBuf);

impl Drop for RackFixtures {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn rack_error(path: &Path, effect: bool, entries: &[scan::Entry]) -> String {
    nks::native_preset_file(path, None, effect, entries).expect("a native Rack route").expect_err("Rack import must fail")
}

fn verify_rack_rejection() {
    deckard_plugins::mark_main_thread();
    module::set_search_paths(Vec::new());
    let dir = std::env::temp_dir().join(format!("deckard-rack-validation-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let fixtures = RackFixtures(dir);
    let path = fixtures.0.join("Synthetic.NKSR");
    // Distinct names make it observable which catalogue entry the resolver handed to the host.
    let mut entries = [
        scan::Entry::from_line("VST3\tFixture\tReaktor 6 FX\t0\tSynthetic FX.vst3\t101112131415161718191A1B1C1D1E1F").unwrap(),
        scan::Entry::from_line("VST3\tFixture\tReaktor 6\t1\tSynthetic Instrument.vst3\t202122232425262728292A2B2C2D2E2F").unwrap(),
    ];
    let error = rack_error(&path, false, &entries);
    assert!(error.starts_with(&format!("{}: ", path.display())), "{error}");

    let valid = nks::fixture(None, 0, "Synthetic", b"fixture state");
    let mut trailing_bytes = valid.clone();
    trailing_bytes.push(0);
    let mut bad_form = valid.clone();
    bad_form[8..12].copy_from_slice(b"TEST");
    let empty_state = nks::fixture(None, 0, "Synthetic", &[]);
    for (bytes, expected) in [
        (&valid[..7], "truncated Reaktor state"),
        (&trailing_bytes, "invalid NKS Rack file size"),
        (&bad_form, "not an NKS preset"),
        (&empty_state, "the NKS Rack has no state"),
    ] {
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(rack_error(&path, false, &entries), expected);
    }

    std::fs::write(&path, &valid).unwrap();
    assert_eq!(rack_error(&path, false, &entries), "Synthetic Instrument: not installed as VST3");
    assert_eq!(rack_error(&path, true, &entries), "Synthetic FX: not installed as VST3");
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| rack_error(&path, true, &entries));
        assert_eq!(worker.join().unwrap(), "Reaktor presets must be opened on the main thread");
    });

    // A catalogue row pointing at a built-in engine cannot provide VST3 import state.
    let builtin = deckard_plugins::native::CLASSES.iter().find(|class| class.name == "Replicant").unwrap();
    entries[1].cid = builtin.cid.iter().map(|byte| format!("{byte:02X}")).collect();
    assert_eq!(rack_error(&path, false, &entries), "Reaktor failed while reading its initial state: VST3 component state is required");
    println!("Synthetic Reaktor racks passed input and host rejection checks");
}

fn verify_rack(path: &Path, bundle: &Path) {
    deckard_plugins::mark_main_thread();
    module::set_search_paths(vec![bundle.parent().unwrap().to_owned()]);
    let entries = scan::vst3_from_moduleinfo(bundle).map(Ok).unwrap_or_else(|| scan::vst3_by_loading(bundle)).expect("scan Reaktor");
    let effect = match read_content(path).expect("read Rack metadata").metadata.kind {
        Some(ContentKind::Effect) => true,
        Some(ContentKind::Instrument) => false,
        _ => panic!("Rack has no instrument or effect kind"),
    };
    let class = if effect { "Reaktor 6 FX" } else { "Reaktor 6" };
    let entry = entries.iter().find(|e| e.name == class).expect("find Reaktor class");
    let resolved = nks::native_preset_file(path, None, effect, &entries).expect("a native Rack route");
    if std::env::var_os("DECKARD_TEST_REAKTOR_MISSING_BLOCKS").is_some() {
        assert!(matches!(resolved, Err(error) if error.contains("required Blocks")), "the Rack must be rejected when Blocks are missing");
        println!("Rack rejected with the Blocks folders hidden");
        return;
    }
    let resolved = resolved.expect("open original Rack");
    assert_eq!(Some(&resolved.id), entry.maschine_id().as_ref());

    let mut host = Host::default();
    let slot = |sound| if effect { Slot::Chain { group: 0, sound, slot: 1 } } else { Slot::Sound { group: 0, sound } };
    let default = host.instance(slot(0), &resolved.id, &resolved.name, &[], 48_000.0).expect("open empty Reaktor");
    let mut default = default.park(Why::Test);
    let default_state = default.state();
    let rack =
        host.instance(slot(1), &resolved.id, &resolved.name, &resolved.chunk, 48_000.0).expect("restore Rack in a fresh Reaktor instance");
    let mut rack = rack.park(Why::Test);
    let state = rack.state();
    assert!(!state.component.is_empty() && state.component != default_state.component, "Reaktor stayed empty");
    let changed = rack.parameters().into_iter().filter(|p| (rack.param_value(p.id) - default.param_value(p.id)).abs() > 0.00001).count();
    assert!(changed > 0, "the rack left all parameters at their default");
    const FRAMES: usize = 512;
    const BLOCKS: usize = 375;
    let (mut output, mut difference) = (0.0, 0.0);
    for block in 0..BLOCKS {
        let tone = |frequency: f64| {
            std::array::from_fn::<_, FRAMES, _>(|i| {
                let t = (block * FRAMES + i) as f64 / 48_000.0;
                (0.4 * (std::f64::consts::TAU * frequency * t).sin()) as f32
            })
        };
        let quarters = block as f64 * FRAMES as f64 / 24_000.0;
        let transport = Transport { tempo: 120.0, playing: true, quarters, numerator: 4, denominator: 4, looped: 0.0 };
        let (left, right) = if effect {
            (tone(110.0), tone(165.0))
        } else {
            match block % 48 {
                0 => rack.note_on(48, 100),
                32 => rack.note_off(48),
                _ => {}
            }
            ([0.0; FRAMES], [0.0; FRAMES])
        };
        let input = effect.then_some((left.as_slice(), right.as_slice()));
        let (wet_left, wet_right) = rack.process_input(FRAMES, &transport, input);
        for (&wet, &dry) in wet_left.iter().chain(wet_right).zip(left.iter().chain(&right)) {
            output += f64::from(wet).powi(2);
            difference += f64::from(wet - dry).powi(2);
        }
    }
    let samples = (2 * FRAMES * BLOCKS) as f64;
    print!("{}: {class}, {changed} changed parameters after recall, output RMS {:.6}", path.display(), (output / samples).sqrt());
    if effect {
        print!(", difference from dry {:.6}", (difference / samples).sqrt());
    }
    println!();
    assert!(output.is_finite() && !rack.is_faulted(), "Reaktor failed during playback");
}

fn verify(path: &Path, name: &str, effect: bool, bundle: &Path) {
    deckard_plugins::mark_main_thread();
    module::set_search_paths(vec![bundle.parent().unwrap().to_owned()]);
    let entries = scan::vst3_from_moduleinfo(bundle).map(Ok).unwrap_or_else(|| scan::vst3_by_loading(bundle)).expect("scan Reaktor");
    let rows = read_reaktor_ensemble(path).expect("read native snapshot index");
    let row = rows.iter().find(|r| r.metadata.name.as_deref() == Some(name)).expect("find preset");
    let resolved = nks::reaktor_factory_snapshot(path, &row.reference, effect, &entries).expect("recall requested snapshot");
    let class = if effect { "Reaktor 6 FX" } else { "Reaktor 6" };
    let entry = entries.iter().find(|e| e.name == class).expect("find plug-in class");
    assert_eq!(Some(&resolved.id), entry.maschine_id().as_ref());

    let slot = if effect { Slot::Chain { group: 0, sound: 0, slot: 1 } } else { Slot::Sound { group: 0, sound: 0 } };
    let mut host = Host::default();
    let restored = host.instance(slot, &resolved.id, class, &resolved.chunk, 48_000.0).expect("restore saved chunk");
    let component = restored.park(Why::Test).state().component;
    // Inspect the NISound root returned by the fresh instance independently of
    // the factory loader's BEER table offsets.
    let tag = component.windows(8).position(|w| w == b"DSINv\0\0\0").expect("saved snapshot root");
    let root = &component[tag - 48..];
    let size = u64::from_le_bytes(root[..8].try_into().unwrap()) as usize;
    assert_eq!(reaktor_saved_selector(&root[..size]).unwrap(), row.reference.selector, "{name}");
    println!("{name}: recalled and restored bank {} program {} in {class}", row.reference.bank, row.reference.program);
}
