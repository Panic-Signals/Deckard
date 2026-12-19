//! SSH on the Maschine+ (Settings ▸ WI-FI ▸ SSH), with a stand-in systemctl that keeps
//! the arguments it was given and says sshd's socket is enabled once it was turned on.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::ssh::Ssh;

/// A stand-in systemctl in `dir`: `start deckard-ssh@on.service` enables SSH (a file
/// `ON`), `@off` disables it; `is-enabled sshd.socket` says which.
pub(crate) fn fake(dir: &Path) -> PathBuf {
    let p = dir.join("systemctl");
    std::fs::write(
        &p,
        format!(
            r#"#!/bin/sh
d="{d}"
echo "$*" >> "$d/calls"
case "$*" in
    "start deckard-ssh@on.service") cp "$d/ssh-password" "$d/set" && touch "$d/ON" ;;
    "start deckard-ssh@off.service") rm -f "$d/ON" ;;
    "is-enabled sshd.socket") if [ -e "$d/ON" ]; then echo enabled; else echo disabled; exit 1; fi ;;
esac
"#,
            d = dir.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    p
}

fn settle(s: &mut Ssh) {
    let until = Instant::now() + Duration::from_secs(10);
    while s.busy() {
        s.poll();
        assert!(Instant::now() < until, "systemctl didn't finish");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn without_the_image_there_is_no_ssh_to_set() {
    let mut s = Ssh::default();
    s.set(true, "abcdefgh".into());
    assert!(!s.available() && !s.busy() && !s.on());
}

#[test]
fn turning_it_on_sets_the_password_and_keeps_it_to_show() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Ssh::with(fake(dir.path()), dir.path().join("ssh-password"));
    s.set(true, "Moog-1234".into());
    settle(&mut s);
    assert!(s.on(), "{}", s.status());
    assert_eq!(s.password(), "Moog-1234");
    assert_eq!(std::fs::read_to_string(dir.path().join("set")).unwrap(), "Moog-1234", "the root job reads it");
    let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.path().join("ssh-password")).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o600, "DECKARD's own");
    // After a restart: on, and its password read back.
    let mut again = Ssh::with(fake(dir.path()), dir.path().join("ssh-password"));
    again.refresh();
    settle(&mut again);
    assert!(again.on());
    assert_eq!(again.password(), "Moog-1234");
}

#[test]
fn turned_off_and_on_again_it_has_the_same_password() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Ssh::with(fake(dir.path()), dir.path().join("ssh-password"));
    s.set(true, "Moog-1234".into());
    settle(&mut s);
    s.set(false, String::new());
    settle(&mut s);
    assert!(!s.on());
    assert_eq!(s.password(), "Moog-1234", "kept");
    assert!(std::fs::read_to_string(dir.path().join("calls")).unwrap().contains("start deckard-ssh@off.service"));
    // After a restart too: on with none typed.
    let mut s = Ssh::with(fake(dir.path()), dir.path().join("ssh-password"));
    s.refresh();
    settle(&mut s);
    assert!(!s.on());
    s.set(true, String::new());
    settle(&mut s);
    assert!(s.on());
    assert_eq!(s.password(), "Moog-1234");
    // Another typed takes its place.
    s.set(true, "Korg-5678".into());
    settle(&mut s);
    assert_eq!((s.on(), s.password()), (true, "Korg-5678"));
    assert_eq!(std::fs::read_to_string(dir.path().join("set")).unwrap(), "Korg-5678");
}

#[test]
fn a_password_shorter_than_eight_isnt_set() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Ssh::with(fake(dir.path()), dir.path().join("ssh-password"));
    s.set(true, "short".into());
    settle(&mut s);
    assert!(!s.on() && !dir.path().join("calls").exists());
}

/// Asked for while it's still looking, it's done after, not lost; and a password can be
/// kept without turning it on.
#[test]
fn what_is_asked_while_its_busy_is_done_after() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Ssh::with(fake(dir.path()), dir.path().join("ssh-password"));
    s.refresh();
    s.set(true, "Moog-1234".into());
    settle(&mut s);
    assert!(s.on(), "{}", s.status());
    s.set(false, "Korg-5678".into());
    settle(&mut s);
    assert_eq!((s.on(), s.password()), (false, "Korg-5678"));
    s.set(true, "two\nlines".into());
    settle(&mut s);
    assert!(!s.on(), "a password is one line");
}
