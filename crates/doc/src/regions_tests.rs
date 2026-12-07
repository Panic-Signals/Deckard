use super::*;
use crate::FileItem;
use crate::block::{Block, decode, encode};
use mxprj::sound_info::SoundInfo;

fn region(position: i64, path: &str) -> Region {
    Region { position, path: path.into(), rate: 48000, length: 96000, start: 0, frames: 48000 }
}

fn regions(d: &Document, g: usize, s: usize) -> Vec<Region> {
    d.project().groups[g].sounds[s].regions.clone()
}

fn reopen(d: &Document) -> Document {
    Document::from_bytes(d.to_bytes().unwrap(), None).unwrap()
}

#[test]
fn set_regions_undoes_and_redoes() {
    let mut d = Document::new_project().unwrap();
    d.set_regions(0, 0, vec![region(960, "b.wav"), region(0, "a.wav")], "Add Audio Clip").unwrap();
    let sorted = vec![region(0, "a.wav"), region(960, "b.wav")];
    assert_eq!(regions(&d, 0, 0), sorted, "kept by position");
    assert_eq!(d.undo_label(), Some("Add Audio Clip"));
    assert!(d.undo());
    assert!(regions(&d, 0, 0).is_empty());
    assert!(d.redo());
    assert_eq!(regions(&d, 0, 0), sorted);
    // The same regions again: no step.
    d.set_regions(0, 0, sorted.clone(), "Again").unwrap();
    assert_eq!(d.undo_label(), Some("Add Audio Clip"));
}

#[test]
fn regions_survive_save_and_open() {
    let mut d = Document::new_project().unwrap();
    let rs = vec![region(0, "Recordings/a.wav"), region(3840, "/abs/with\ttab.wav")];
    d.set_regions(0, 3, rs.clone(), "Record").unwrap();
    let back = reopen(&d);
    assert_eq!(regions(&back, 0, 3), rs);
    assert!(!back.is_dirty(), "reading the block is no edit");
    assert_eq!(regions(&reopen(&back), 0, 3), rs, "and saved again, still there");
}

/// Review Focus 1: a sound moved (its group traded places, or cut and pasted onto
/// another pad) keeps its regions, saved and reopened.
#[test]
fn a_sound_moved_keeps_its_regions() {
    let mut d = Document::new_project().unwrap();
    d.add_group().unwrap();
    let rs = vec![region(480, "a.wav")];
    d.set_regions(1, 2, rs.clone(), "Record").unwrap();
    d.swap_groups(0, 1).unwrap();
    assert_eq!(regions(&d, 0, 2), rs);
    assert!(regions(&d, 1, 2).is_empty());
    let back = reopen(&d);
    assert_eq!(regions(&back, 0, 2), rs);
    assert!(regions(&back, 1, 2).is_empty());
    // Cut and pasted onto another pad.
    let clip = d.copy_sound(0, 2).unwrap();
    d.paste_sounds(0, 7, &[clip]).unwrap();
    d.reset_sound(0, 2).unwrap();
    let back = reopen(&d);
    assert_eq!(regions(&back, 0, 7), rs);
    assert!(regions(&back, 0, 2).is_empty());
}

/// Review Focus 1: a group deleted above leaves each region on its own sound.
#[test]
fn a_group_deleted_above_leaves_them_on_their_sound() {
    let mut d = Document::new_project().unwrap();
    d.add_group().unwrap();
    d.add_group().unwrap();
    let (a, b) = (vec![region(0, "a.wav")], vec![region(960, "b.wav")]);
    d.set_regions(1, 4, a.clone(), "Record").unwrap();
    d.set_regions(2, 4, b.clone(), "Record").unwrap();
    d.delete_group(0).unwrap();
    let back = reopen(&d);
    for doc in [&d, &back] {
        assert_eq!(regions(doc, 0, 4), a);
        assert_eq!(regions(doc, 1, 4), b);
        assert!(doc.project().groups.iter().flat_map(|g| &g.sounds).filter(|s| !s.regions.is_empty()).count() == 2);
    }
}

#[test]
fn a_copied_sound_brings_its_regions() {
    let mut d = Document::new_project().unwrap();
    let rs = vec![region(0, "a.wav")];
    d.set_regions(0, 1, rs.clone(), "Record").unwrap();
    let clip = d.copy_sound(0, 1).unwrap();
    d.paste_sounds(0, 5, &[clip]).unwrap();
    assert_eq!(regions(&d, 0, 1), rs);
    assert_eq!(regions(&d, 0, 5), rs);
    assert_eq!(regions(&reopen(&d), 0, 5), rs);
}

/// The Group file of a new project, its first sound named.
fn group_file() -> Vec<u8> {
    let mut src = Document::new_project().unwrap();
    src.rename(crate::Target::Sound(0, 0), "Loaded").unwrap();
    src.set_regions(0, 0, vec![region(0, "theirs.wav")], "Record").unwrap();
    src.file_bytes(FileItem::Group(0), &SoundInfo::default()).unwrap()
}

#[test]
fn load_sound_keeps_regions() {
    let mut src = Document::new_project().unwrap();
    src.rename(crate::Target::Sound(0, 0), "Loaded").unwrap();
    src.set_regions(0, 0, vec![region(0, "theirs.wav")], "Record").unwrap();
    let bytes = src.file_bytes(FileItem::Sound(0, 0), &SoundInfo::default()).unwrap();
    let mut d = Document::new_project().unwrap();
    let rs = vec![region(960, "mine.wav")];
    d.set_regions(0, 0, rs.clone(), "Record").unwrap();
    d.load_sound_file(0, 0, &bytes).unwrap();
    assert_eq!(d.project().groups[0].sounds[0].name, "Loaded");
    assert_eq!(regions(&d, 0, 0), rs, "the pad's regions stay, as its notes do");
    assert_eq!(regions(&reopen(&d), 0, 0), rs);
}

#[test]
fn load_group_keeps_regions() {
    let bytes = group_file();
    let mut d = Document::new_project().unwrap();
    let rs = vec![region(960, "mine.wav")];
    d.set_regions(0, 0, rs.clone(), "Record").unwrap();
    d.load_group_file_with(0, &bytes, true, false).unwrap();
    assert_eq!(d.project().groups[0].sounds[0].name, "Loaded");
    assert_eq!(regions(&d, 0, 0), rs);
    assert_eq!(regions(&reopen(&d), 0, 0), rs);
}

#[test]
fn load_group_with_patterns_removes_them() {
    let bytes = group_file();
    let mut d = Document::new_project().unwrap();
    let rs = vec![region(960, "mine.wav")];
    d.set_regions(0, 0, rs.clone(), "Record").unwrap();
    d.load_group_file_with(0, &bytes, true, true).unwrap();
    assert_eq!(d.project().groups[0].sounds[0].name, "Loaded");
    assert!(regions(&d, 0, 0).is_empty());
    assert!(regions(&reopen(&d), 0, 0).is_empty());
    assert!(d.undo());
    assert_eq!(regions(&d, 0, 0), rs);
}

#[test]
fn reset_sound_removes_them_and_undoes() {
    let mut d = Document::new_project().unwrap();
    let rs = vec![region(0, "a.wav")];
    d.set_regions(0, 3, rs.clone(), "Record").unwrap();
    d.reset_sound(0, 3).unwrap();
    assert!(regions(&d, 0, 3).is_empty());
    assert_eq!(d.undo_label(), Some("Reset Sound"));
    assert!(d.undo());
    assert_eq!(regions(&d, 0, 3), rs);
}

#[test]
fn move_region_is_one_step() {
    let mut d = Document::new_project().unwrap();
    d.set_regions(0, 0, vec![region(0, "a.wav"), region(960, "b.wav")], "Record").unwrap();
    d.set_regions(0, 2, vec![region(1920, "c.wav")], "Record").unwrap();
    d.move_region((0, 0, 1), (0, 2), 0).unwrap();
    assert_eq!(regions(&d, 0, 0), vec![region(0, "a.wav")]);
    assert_eq!(regions(&d, 0, 2), vec![region(0, "b.wav"), region(1920, "c.wav")]);
    assert!(d.undo());
    assert_eq!(regions(&d, 0, 0), vec![region(0, "a.wav"), region(960, "b.wav")]);
    assert_eq!(regions(&d, 0, 2), vec![region(1920, "c.wav")]);
    // Along its own sound.
    d.move_region((0, 0, 0), (0, 0), 3840).unwrap();
    assert_eq!(regions(&d, 0, 0), vec![region(960, "b.wav"), region(3840, "a.wav")]);
    // One that isn't there.
    assert!(d.move_region((0, 0, 5), (0, 1), 0).is_err());
    assert!(d.move_region((0, 0, 0), (0, 99), 0).is_err());
}

#[test]
fn a_file_in_the_project_folder_is_stored_relatively() {
    let song = Path::new("/p/Song.mxprj");
    assert_eq!(stored_path(Some(song), Path::new("/p/Recordings/a.wav")), "Recordings/a.wav");
    assert_eq!(stored_path(Some(song), Path::new("/q/a.wav")), "/q/a.wav");
    assert_eq!(stored_path(None, Path::new("/p/Recordings/a.wav")), "/p/Recordings/a.wav");
    assert_eq!(resolved_path(Some(song), "Recordings/a.wav"), Path::new("/p/Recordings/a.wav"));
    assert_eq!(resolved_path(Some(song), "/q/a.wav"), Path::new("/q/a.wav"));
    assert_eq!(resolved_path(None, "Recordings/a.wav"), Path::new("Recordings/a.wav"));
}

#[test]
fn save_as_elsewhere_copies_relative_files() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, b, c) = (tmp.path().join("a"), tmp.path().join("b"), tmp.path().join("c"));
    for dir in [&a, &b, &c] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let mut d = Document::new_project().unwrap();
    d.save_as(&a.join("Song.mxprj")).unwrap();
    std::fs::create_dir_all(a.join("Recordings")).unwrap();
    std::fs::write(a.join("Recordings/x.wav"), b"x").unwrap();
    let outside = c.join("abs.wav");
    std::fs::write(&outside, b"abs").unwrap();
    let abs = outside.to_string_lossy().into_owned();
    d.set_regions(0, 0, vec![region(0, "Recordings/x.wav"), region(960, &abs)], "Record").unwrap();
    d.save_as(&b.join("Song.mxprj")).unwrap();
    assert_eq!(std::fs::read(b.join("Recordings/x.wav")).unwrap(), b"x");
    let mut names: Vec<String> = std::fs::read_dir(&b).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["Recordings", "Song.mxprj"], "the absolute one isn't copied");
    // Saved over it again: a file already there is left.
    std::fs::write(b.join("Recordings/x.wav"), b"edited").unwrap();
    d.save_as(&b.join("Song.mxprj")).unwrap();
    assert_eq!(std::fs::read(b.join("Recordings/x.wav")).unwrap(), b"edited");
    // A copy that fails (its folder can't be made: a file has the name) names the
    // file, and nothing is written.
    let e = tmp.path().join("e");
    std::fs::create_dir_all(&e).unwrap();
    std::fs::write(e.join("Recordings"), b"in the way").unwrap();
    let err = d.save_as(&e.join("Song.mxprj")).unwrap_err();
    assert!(err.contains("x.wav"), "{err}");
    assert!(!e.join("Song.mxprj").exists());
    assert_eq!(d.path(), Some(b.join("Song.mxprj").as_path()));
}

#[test]
fn save_as_skips_a_file_that_is_missing() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
    for dir in [&a, &b] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let mut d = Document::new_project().unwrap();
    d.save_as(&a.join("Song.mxprj")).unwrap();
    std::fs::create_dir_all(a.join("Recordings")).unwrap();
    std::fs::write(a.join("Recordings/here.wav"), b"here").unwrap();
    d.set_regions(0, 0, vec![region(0, "Recordings/gone.wav"), region(960, "Recordings/here.wav")], "Record").unwrap();
    d.save_as(&b.join("Song.mxprj")).unwrap();
    assert!(b.join("Song.mxprj").exists());
    assert!(!b.join("Recordings/gone.wav").exists());
    assert_eq!(std::fs::read(b.join("Recordings/here.wav")).unwrap(), b"here", "the others still copied");
    assert_eq!(regions(&Document::open(&b.join("Song.mxprj")).unwrap(), 0, 0).len(), 2, "the region stays");
}

/// Save a Copy As: the copy's relative region files are copied beside it, by the same
/// rules as Save As, and the document stays where it was.
#[test]
fn a_copy_elsewhere_brings_its_relative_files() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
    for dir in [&a, &b] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let mut d = Document::new_project().unwrap();
    d.save_as(&a.join("Song.mxprj")).unwrap();
    std::fs::create_dir_all(a.join("Recordings")).unwrap();
    std::fs::write(a.join("Recordings/x.wav"), b"x").unwrap();
    std::fs::write(a.join("Recordings/y.wav"), b"y").unwrap();
    let regions = vec![region(0, "Recordings/x.wav"), region(960, "Recordings/y.wav"), region(1920, "Recordings/gone.wav")];
    d.set_regions(0, 0, regions, "Record").unwrap();
    // One already there is left.
    std::fs::create_dir_all(b.join("Recordings")).unwrap();
    std::fs::write(b.join("Recordings/y.wav"), b"edited").unwrap();
    d.copy_region_files_for(&b.join("Copy.mxprj")).unwrap();
    assert_eq!(std::fs::read(b.join("Recordings/x.wav")).unwrap(), b"x");
    assert_eq!(std::fs::read(b.join("Recordings/y.wav")).unwrap(), b"edited");
    assert!(!b.join("Recordings/gone.wav").exists(), "a missing one is skipped");
    assert_eq!(d.path(), Some(a.join("Song.mxprj").as_path()), "the document stays where it was");
    // Into its own folder: nothing to copy.
    d.copy_region_files_for(&a.join("Copy.mxprj")).unwrap();
}

#[test]
fn an_older_block_still_reads() {
    let b = Block { regions: vec![(0, 1, "0\t48000\t1\t0\t1\ta.wav\n".into())], ..Block::default() };
    assert_eq!(decode(&encode(&b)).unwrap(), b);
    // Version 15: the same bytes without the regions' count at the end.
    let b = Block { lfos: "x".into(), ..Block::default() };
    let mut old = encode(&b);
    old.truncate(old.len() - 4);
    old[..4].copy_from_slice(&15u32.to_le_bytes());
    assert_eq!(decode(&old).unwrap(), b);
}
