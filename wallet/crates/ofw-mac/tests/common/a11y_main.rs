//! Main-thread test runner for headless macOS AppKit `harness = false` integration tests.

use std::ffi::c_char;
use std::mem::transmute;

use super::a11y_objc::{sel, Bool, Id, Sel, YES};
use super::runner_args::{matches_opts, parse_runner_args};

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

/// `run_main_thread_tests` runs `tests` serially on the main thread with libtest-style filters,
/// `--skip`, `--exact`, `--list` and `--ignored`, and prints libtest-style counts.
pub fn run_main_thread_tests(tests: &[(&str, fn())]) {
    assert!(
        is_main_thread(),
        "headless AppKit tests must run on the OS main thread"
    );
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let opts = parse_runner_args(&raw);
    let selected: Vec<&(&str, fn())> = tests
        .iter()
        .filter(|(name, _)| matches_opts(name, &opts))
        .collect();
    if opts.list {
        list_tests(&selected);
        return;
    }
    println!("\nrunning {} tests", selected.len());
    for (name, func) in &selected {
        func();
        println!("test {name} ... ok");
    }
    let (passed, filtered) = (selected.len(), tests.len() - selected.len());
    let counts =
        format!("{passed} passed; 0 failed; 0 ignored; 0 measured; {filtered} filtered out");
    println!("\ntest result: ok. {counts}\n");
}

fn list_tests(selected: &[&(&str, fn())]) {
    for (name, _) in selected {
        println!("{name}: test");
    }
    println!("\n{} tests, 0 benchmarks", selected.len());
}
