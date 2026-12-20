//! Compile the small Objective-C boundary only for the macOS host API.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        arch => panic!("unsupported macOS architecture {arch}"),
    };
    println!("cargo:rerun-if-changed=native/camera_limits.h");
    println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    println!("cargo:rerun-if-env-changed=SDKROOT");
    let mut archive = Command::new("ar");
    archive.arg("rcs").arg(out.join("libofw_camera.a"));
    for name in ["devices", "capture"] {
        println!("cargo:rerun-if-changed=native/{name}.m");
        let object = out.join(format!("{name}.o"));
        compile(name, arch, &object);
        archive.arg(object);
    }
    assert!(archive.status().unwrap().success());
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=ofw_camera");
    println!("cargo:rustc-link-lib=objc");
    link_frameworks();
}

fn link_frameworks() {
    for framework in [
        "CoreFoundation",
        "Foundation",
        "AVFoundation",
        "CoreVideo",
        "CoreMedia",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}

fn compile(name: &str, arch: &str, object: &std::path::Path) {
    // ARC must release local references even if a framework throws.
    let mut clang = Command::new("clang");
    if env::var_os("MACOSX_DEPLOYMENT_TARGET").is_none() {
        let minimum = if arch == "arm64" { "11.0" } else { "10.12" };
        clang.env("MACOSX_DEPLOYMENT_TARGET", minimum);
    }
    clang.args([
        "-arch",
        arch,
        "-fobjc-arc",
        "-fobjc-arc-exceptions",
        "-fblocks",
    ]);
    clang
        .args(["-Wall", "-Wextra", "-c"])
        .arg(format!("native/{name}.m"));
    assert!(clang.arg("-o").arg(object).status().unwrap().success());
}
