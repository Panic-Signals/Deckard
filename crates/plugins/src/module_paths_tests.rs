use std::path::PathBuf;

use super::with_env_paths;

#[test]
fn env_folders_are_added_after_the_defaults() {
    let base = vec![PathBuf::from("/usr/lib/vst3")];
    let env = std::env::join_paths(["/ni/plugins/vst", "", "/usr/lib/vst3", "/sd/VST"]).unwrap();
    let got = with_env_paths(base, Some(&env));
    assert_eq!(got, vec![PathBuf::from("/usr/lib/vst3"), PathBuf::from("/ni/plugins/vst"), PathBuf::from("/sd/VST")]);
}

#[test]
fn no_env_keeps_the_defaults() {
    assert_eq!(with_env_paths(vec![PathBuf::from("/a")], None), vec![PathBuf::from("/a")]);
}

#[test]
fn scanned_class_uses_its_bundle_even_with_an_ensemble_display_name() {
    let cid = *b"1234567890abcdef";
    let unrelated = PathBuf::from("Guitar Rig 7.vst3");
    let reaktor = PathBuf::from("Reaktor 6.vst3");
    let paths = vec![unrelated.clone(), reaktor.clone()];
    let known = [reaktor.clone()];
    let ranked = super::rank_bundles(paths, &cid, "Prism FX", &known);
    assert_eq!(ranked, vec![reaktor, unrelated]);
}
