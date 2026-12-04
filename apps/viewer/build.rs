//! The build's own git hash, for the Tablet View panel: screenshots of a pairing
//! panel name the exact binary they came from, so no one has to ask which build
//! a tablet is talking to. Works offline (`git rev-parse` reads the checkout,
//! never the network); "unknown" outside a git tree. No rerun-if gate, so the
//! script re-resolves on every package change and the hash can never go stale.

fn main() {
    let hash = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .and_then(|out| if out.status.success() { String::from_utf8(out.stdout).ok() } else { None })
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=DECKARD_GIT_HASH={hash}");

    // The commit alone cannot name an uncommitted build, and this panel is rebuilt far more often
    // than it is committed — so two different binaries showed the same "build" line and a screenshot
    // could not say which one it came from. A working-tree mark and the build's clock fix that.
    let dirty = std::process::Command::new("git")
        // Untracked files are excluded: a scratch note must not mark a binary dirty, and the
        // mark exists to say "this binary is not the commit".
        .args(["status", "--porcelain", "--untracked-files=no"])
        .output()
        .ok()
        .is_some_and(|out| out.status.success() && !out.stdout.is_empty());
    println!("cargo:rustc-env=DECKARD_BUILD_MARK={}", if dirty { "+" } else { "" });
    let time = std::process::Command::new("date")
        .args(["+%Y-%m-%dT%H:%M"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_default();
    println!("cargo:rustc-env=DECKARD_BUILD_TIME={time}");
}
