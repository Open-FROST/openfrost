//! This crate runs OpenFROST Wallet in a native macOS AppKit window.
//!
//! Pure translation functions build on every target so tests verify key codes, modifier masks,
//! coordinates, display scaling, text input state and menus without opening a window. AppKit and
//! CoreGraphics calls compile only on macOS.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]
#![warn(missing_docs)]

use ofw_ui::{App, Size};

pub mod events;
mod keycodes;
pub mod menu;
pub mod text_input;

#[cfg(target_os = "macos")]
mod app;
#[cfg(target_os = "macos")]
mod app_ime;
#[cfg(target_os = "macos")]
mod cg;
#[cfg(target_os = "macos")]
mod clipboard;
#[cfg(target_os = "macos")]
mod menu_mac;
#[cfg(target_os = "macos")]
mod objc;
#[cfg(target_os = "macos")]
mod objc_msg;
#[cfg(target_os = "macos")]
mod text_input_mac;
#[cfg(target_os = "macos")]
mod view;
#[cfg(target_os = "macos")]
mod view_input;
#[cfg(target_os = "macos")]
mod window;

/// `run` shows `app` in a native macOS window titled `title` with minimum content size `min_size`.
///
/// The function runs on the main thread and never returns. On operating systems other than macOS,
/// this call panics because AppKit exists only on macOS.
#[cfg(target_os = "macos")]
pub fn run(app: App, title: &str, min_size: Size) -> ! {
    app::run(app, title, min_size)
}

/// `run` shows `app` in a native macOS window titled `title` with minimum content size `min_size`.
///
/// The function runs on the main thread and never returns. On operating systems other than macOS,
/// this call panics because AppKit exists only on macOS.
#[cfg(not(target_os = "macos"))]
pub fn run(_app: App, _title: &str, _min_size: Size) -> ! {
    panic!("ofw-mac runs only on macOS")
}
