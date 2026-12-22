use crate::debug_log::{FILE, KEPT, Log, Splitter, old_file};

#[test]
fn lines_are_kept_in_order_and_numbered() {
    let mut log = Log::new();
    log.add("one\ntwo\r\n", 1.0);
    log.add("three", 2.5);
    let lines = log.lines();
    assert_eq!(lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["one", "two", "three"]);
    assert_eq!(lines.iter().map(|l| l.seq).collect::<Vec<_>>(), [0, 1, 2]);
    assert_eq!(lines[2].secs, 2.5);
    assert_eq!(log.next(), 3);
}

#[test]
fn only_the_newest_lines_stay_in_memory() {
    let mut log = Log::new();
    for i in 0..KEPT + 10 {
        log.add(&format!("line {i}"), 0.0);
    }
    let lines = log.lines();
    assert_eq!(lines.len(), KEPT);
    assert_eq!(lines[0].text, "line 10");
    assert_eq!(log.next(), (KEPT + 10) as u64, "the count goes on, so a reader sees there is news");
    log.clear();
    assert!(log.lines().is_empty());
    assert_eq!(log.next(), (KEPT + 10) as u64);
}

#[test]
fn a_very_long_line_is_cut_on_a_character() {
    let mut log = Log::new();
    log.add(&"é".repeat(3000), 0.0);
    let text = &log.lines()[0].text;
    assert!(text.ends_with('…') && text.chars().count() <= 1001, "{}", text.chars().count());
}

#[test]
fn the_file_gets_what_was_kept_before_it_and_what_comes_after() {
    let dir = tempfile::tempdir().unwrap();
    let mut log = Log::new();
    log.add("before the file", 0.25);
    log.write_to(dir.path(), "DECKARD test started").unwrap();
    log.add("after it", 1.5);
    assert_eq!(log.path(), Some(dir.path().join(FILE).as_path()));
    let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
    assert_eq!(text, "=== DECKARD test started ===\n     0.250  before the file\n     1.500  after it\n");
    // The next run adds to it.
    let mut again = Log::new();
    again.write_to(dir.path(), "DECKARD test started again").unwrap();
    let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
    assert!(text.contains("after it\n=== DECKARD test started again ===\n"));
}

#[test]
fn a_file_grown_too_big_starts_again_and_the_old_one_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    std::fs::write(&path, vec![b'x'; 2 * 1024 * 1024 + 1]).unwrap();
    let mut log = Log::new();
    log.write_to(dir.path(), "new run").unwrap();
    assert!(std::fs::metadata(old_file(&path)).unwrap().len() > 2 * 1024 * 1024, "the old log is beside it");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "=== new run ===\n");
    // While running, too.
    let big = "y".repeat(1500);
    for _ in 0..1500 {
        log.add(&big, 0.0);
    }
    assert!(std::fs::metadata(&path).unwrap().len() < 2 * 1024 * 1024 + 4096);
    assert!(std::fs::read_to_string(old_file(&path)).unwrap().starts_with("=== new run ==="));
}

#[test]
fn bytes_become_lines_as_their_ends_arrive() {
    let mut s = Splitter::default();
    assert!(s.feed(b"half a li").is_empty());
    assert_eq!(s.feed(b"ne\nand a whole one\r\nthen"), ["half a line", "and a whole one"]);
    assert_eq!(s.feed(b" \xff bad bytes\n"), ["then \u{fffd} bad bytes"]);
    // Text that never ends its line still comes out.
    let out = s.feed(&vec![b'z'; 5000]);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].len(), 5000);
}

/// The reader passes on every byte to where stderr went, and keeps each line.
#[cfg(unix)]
#[test]
fn what_is_written_is_passed_on_and_kept() {
    let mut fds = [0i32; 2];
    // SAFETY: a pipe of this test's own; both ends are closed below.
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    let (read, write) = (fds[0], fds[1]);
    let reader = std::thread::spawn(move || {
        let (mut passed, mut kept) = (Vec::new(), Vec::new());
        crate::debug_log::pump(read, |b| passed.extend_from_slice(b), |l| kept.push(l.to_string()));
        (passed, kept)
    });
    let text = b"[deckard] first\nplug-in said this\nno end";
    // SAFETY: `text` is valid for its length; closing the writing end ends the pump.
    unsafe {
        assert_eq!(libc::write(write, text.as_ptr().cast(), text.len()), text.len() as isize);
        libc::close(write);
    }
    let (passed, kept) = reader.join().unwrap();
    // SAFETY: the reading end is this test's, and the pump has returned.
    unsafe { libc::close(read) };
    assert_eq!(passed, text);
    assert_eq!(kept, ["[deckard] first", "plug-in said this"]);
}
