//! Set DECKARD_TEST_NI_LIBRARIES to the parent of the Monark and Prism folders
//! and DECKARD_TEST_REAKTOR_VST3 to the installed Reaktor 6 VST3 bundle.
use deckard_ni_content::metadata::{read_reaktor_ensemble, reaktor_saved_selector};
use deckard_plugins::{Host, Slot, Why, module, nks, scan};
use std::path::Path;
use std::process::Command;

const CASES: &[(&str, &str, bool)] = &[
    ("Monark/Monark.ens", "Bass Sting", false),
    ("Monark/Monark.ens", "Tawlk", false),
    ("Prism/Prism.rkplr", "Staring at the Sun", false),
    ("Prism/Prism FX.rkplr", "Jacobs Ladder", true),
];

fn main() {
    let Some(root) = std::env::var_os("DECKARD_TEST_NI_LIBRARIES") else {
        println!("reaktor_factory_recall skipped (DECKARD_TEST_NI_LIBRARIES unset)");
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
