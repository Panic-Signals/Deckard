use super::*;

/// NI's plists keep the startup disk's name from when the library was installed.
#[test]
fn a_renamed_startup_disk_still_finds_its_libraries() {
    let t = tempfile::tempdir().unwrap();
    let (volumes, startup) = (t.path().join("Volumes"), t.path().join("startup"));
    let library = startup.join("Users/Shared/Piano Library");
    std::fs::create_dir_all(&library).unwrap();
    std::fs::create_dir_all(volumes.join("External/Users/Shared")).unwrap();
    let resolve = |value| hfs_to_posix_in(value, &volumes, &startup);
    assert_eq!(resolve("Macintosh HD:Users:Shared:Piano Library:"), library);
    // Nothing there either: the path stays on the disk that was named.
    assert_eq!(resolve("Macintosh HD:Users:Shared:Gone Library:"), volumes.join("Macintosh HD/Users/Shared/Gone Library"));
    // A disk that is there is never swapped for the startup one.
    assert_eq!(resolve("External:Users:Shared:Piano Library:"), volumes.join("External/Users/Shared/Piano Library"));
}
