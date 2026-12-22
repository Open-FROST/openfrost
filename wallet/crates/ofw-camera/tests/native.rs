//! Exercise the Objective-C boundary without enumerating or opening a camera.
#![cfg(target_os = "macos")]

use std::path::Path;
use std::process::{self, Command};

#[test]
fn synthetic_bridge() {
    run("bridge");
}

#[test]
fn synthetic_delegate() {
    run("delegate");
}

fn run(name: &str) {
    // Keep the test copies of the Objective-C classes out of the library process.
    let executable =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ofw-camera-{name}-{}", process::id()));
    let build = compiler()
        .arg(format!("tests/{name}.m"))
        .arg("-o")
        .arg(&executable)
        .status()
        .unwrap();
    assert!(build.success(), "compiling {name}.m failed with {build}");
    let result = Command::new(&executable).status();
    std::fs::remove_file(&executable).unwrap();
    let status = result.unwrap();
    assert!(status.success(), "{name} failed with {status}");
}

fn compiler() -> Command {
    let mut clang = Command::new("clang");
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    };
    clang.args([
        "-arch",
        arch,
        "-fobjc-arc",
        "-fobjc-arc-exceptions",
        "-fblocks",
    ]);
    clang.args(["-Wall", "-Wextra", "-Werror", "-Inative"]);
    for framework in [
        "Foundation",
        "CoreFoundation",
        "AVFoundation",
        "CoreMedia",
        "CoreVideo",
    ] {
        clang.args(["-framework", framework]);
    }
    clang
}
