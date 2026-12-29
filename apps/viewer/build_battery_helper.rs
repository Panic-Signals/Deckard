use std::{env, fs, path::PathBuf, process::Command};

pub(crate) fn build() {
    println!("cargo:rerun-if-changed=battery-helper");
    println!("cargo:rerun-if-changed=build_battery_helper.rs");
    println!("cargo:rerun-if-env-changed=DECKARD_REQUIRE_BATTERY_HELPER");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") || env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64") {
        return;
    }
    let rustc = env::var_os("RUSTC").expect("Cargo provides RUSTC");
    let target = "x86_64-pc-windows-msvc";
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo provides OUT_DIR")).join("battery-helper.exe");
    let libs = Command::new(&rustc).args(["--print", "target-libdir", "--target", target]).output().expect("query rustc");
    let libraries = PathBuf::from(String::from_utf8_lossy(&libs.stdout).trim());
    println!("cargo:rerun-if-changed={}", libraries.display());
    if !libs.status.success() || !libraries.is_dir() {
        assert!(
            env::var_os("DECKARD_REQUIRE_BATTERY_HELPER").is_none(),
            "install the pinned {target} Rust target before packaging Deckard"
        );
        println!("cargo:warning=Battery kit loading requires the pinned {target} Rust target; run mise install");
        fs::write(out, []).expect("record the missing Battery helper");
        return;
    }
    let status = Command::new(rustc)
        .args([
            "--edition=2024",
            "--target",
            target,
            "--crate-name",
            "deckard_battery_helper",
            "-C",
            "linker=rust-lld",
            "-C",
            "default-linker-libraries=no",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=s",
            "-C",
            "strip=symbols",
            "-C",
            "link-arg=/nodefaultlib",
            "-C",
            "link-arg=/entry:mainCRTStartup",
            "-C",
            "link-arg=/subsystem:console",
            "battery-helper/main.rs",
            "-o",
        ])
        .arg(&out)
        .status()
        .expect("start the Battery helper build");
    assert!(status.success(), "Battery helper build failed");
}
