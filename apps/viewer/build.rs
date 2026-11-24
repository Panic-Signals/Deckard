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
}
