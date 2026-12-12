//! Main-thread test runner for headless macOS AppKit `harness = false` integration tests.

use std::ffi::c_char;
use std::mem::transmute;

use super::a11y_objc::{sel, Bool, Id, Sel, YES};

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn objc_msgSend();
}

pub fn is_main_thread() -> bool {
    // SAFETY: `NSThread` responds to `isMainThread` on every thread.
    unsafe {
        let cls = objc_getClass(c"NSThread".as_ptr());
        let f: extern "C" fn(Id, Sel) -> Bool = transmute(objc_msgSend as *const ());
        f(cls, sel(c"isMainThread")) == YES
    }
}

pub fn run_main_thread_tests(tests: &[(&str, fn())]) {
    assert!(
        is_main_thread(),
        "headless AppKit tests must run on the OS main thread"
    );
    let args: Vec<String> = std::env::args().skip(1).collect();
    let exact = args.iter().any(|a| a == "--exact");
    let filters: Vec<&str> = args
        .iter()
        .filter(|a| !a.starts_with('-'))
        .map(String::as_str)
        .collect();
    for &(name, func) in tests {
        if matches_filters(name, &filters, exact) {
            func();
        }
    }
}

fn matches_filters(name: &str, filters: &[&str], exact: bool) -> bool {
    if filters.is_empty() {
        return true;
    }
    filters
        .iter()
        .any(|f| if exact { name == *f } else { name.contains(f) })
}
