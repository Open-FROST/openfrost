//! Ignored manual VoiceOver check that inspects a live macOS window through `AXUIElement`.

#![cfg(target_os = "macos")]

use std::ffi::{c_char, c_void, CStr};
use std::path::PathBuf;
use std::process::Command;
use std::ptr::null_mut;
use std::thread::sleep;
use std::time::Duration;

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type AXUIElementRef = *const c_void;
type AXError = i32;

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_AX_ERROR_SUCCESS: AXError = 0;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFStringCreateWithCString(
        alloc: CFTypeRef,
        c_str: *const c_char,
        encoding: u32,
    ) -> CFStringRef;
    fn CFRelease(cf: CFTypeRef);
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> AXError;
}

fn cf_str(text: &CStr) -> CFStringRef {
    // SAFETY: `text` is a nul-terminated UTF-8 C string and `null_mut()` selects default allocator.
    unsafe { CFStringCreateWithCString(null_mut(), text.as_ptr(), K_CF_STRING_ENCODING_UTF8) }
}

fn copy_ax_attr(elem: AXUIElementRef, attr: &CStr) -> Option<CFTypeRef> {
    let key = cf_str(attr);
    let mut out: CFTypeRef = null_mut();
    // SAFETY: `elem` is a live `AXUIElementRef`, `key` is a `CFStringRef`, and `out` is writable.
    let err = unsafe { AXUIElementCopyAttributeValue(elem, key, &mut out) };
    // SAFETY: `key` was created with `CFStringCreateWithCString` above.
    unsafe { CFRelease(key) };
    (err == K_AX_ERROR_SUCCESS && !out.is_null()).then_some(out)
}

fn build_window_example() -> PathBuf {
    let exe = std::env::current_exe().expect("test binary path resolves");
    let profile_dir = exe
        .parent()
        .and_then(|deps| deps.parent())
        .expect("target profile directory exists");
    let mut cmd = Command::new(env!("CARGO"));
    cmd.args([
        "build",
        "--offline",
        "--locked",
        "-p",
        "ofw-mac",
        "--example",
        "window",
    ]);
    if profile_dir.file_name().is_some_and(|n| n == "release") {
        cmd.arg("--release");
    }
    assert!(cmd.status().expect("cargo build runs").success());
    profile_dir
        .join("examples")
        .join(format!("window{}", std::env::consts::EXE_SUFFIX))
}

#[test]
#[ignore = "opens a native macOS window and queries AXUIElement for manual VoiceOver checks"]
fn voiceover_sees_the_demo() {
    let bin = build_window_example();
    let mut child = Command::new(bin).spawn().expect("window example starts");
    sleep(Duration::from_secs(2));
    // SAFETY: `child.id()` is the live child process id on macOS.
    let app_ax = unsafe { AXUIElementCreateApplication(child.id() as i32) };
    let windows = copy_ax_attr(app_ax, c"AXWindows");
    if let Some(val) = windows {
        // SAFETY: `val` is a retained CoreFoundation object returned by `AXUIElementCopyAttributeValue`.
        unsafe { CFRelease(val) };
    }
    // SAFETY: `app_ax` was returned by `AXUIElementCreateApplication`.
    unsafe { CFRelease(app_ax) };
    let _ = child.kill();
    let _ = child.wait();
    assert!(windows.is_some(), "AXUIElement exposes the demo window");
}
