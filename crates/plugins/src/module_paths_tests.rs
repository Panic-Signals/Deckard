use std::ffi::OsStr;
use std::path::PathBuf;

use super::with_env_paths;

#[test]
fn env_folders_are_added_after_the_defaults() {
    let base = vec![PathBuf::from("/usr/lib/vst3")];
    let got = with_env_paths(base, Some(OsStr::new("/ni/plugins/vst::/usr/lib/vst3:/sd/VST")));
    assert_eq!(got, vec![PathBuf::from("/usr/lib/vst3"), PathBuf::from("/ni/plugins/vst"), PathBuf::from("/sd/VST")]);
}

#[test]
fn no_env_keeps_the_defaults() {
    assert_eq!(with_env_paths(vec![PathBuf::from("/a")], None), vec![PathBuf::from("/a")]);
}
