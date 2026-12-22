//! This crate runs OpenFROST Wallet in a native macOS AppKit window.
//!
//! Pure translation functions build on every target so tests verify keys, coordinates, scaling,
//! text input and menus without a window. AppKit and CoreGraphics modules compile only on macOS.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]
#![warn(missing_docs)]

use ofw_ui::{App, Size};

pub mod a11y;
pub mod effects;
pub mod events;
mod key_wipe;
mod keycodes;
pub mod menu;
mod menu_bar;
pub mod secure;
pub mod secure_keys;
pub mod text_input;
mod text_input_batch;
mod text_input_drive;
mod text_input_key_down;
mod text_input_pair;
mod text_input_query;
mod text_input_sync;
mod text_input_utf16;
mod text_input_widths;
mod wipe;

#[cfg(target_os = "macos")]
mod app;
#[cfg(target_os = "macos")]
mod app_delegate;
#[cfg(target_os = "macos")]
mod app_effects;
#[cfg(target_os = "macos")]
mod app_host;
#[cfg(target_os = "macos")]
mod app_ime;
#[cfg(target_os = "macos")]
mod app_keys;
#[cfg(target_os = "macos")]
mod app_state;
#[cfg(target_os = "macos")]
mod cg;
#[cfg(target_os = "macos")]
mod clipboard;
#[cfg(target_os = "macos")]
mod menu_mac;
#[cfg(target_os = "macos")]
mod menu_target;
#[cfg(target_os = "macos")]
mod native_title;
#[cfg(target_os = "macos")]
mod objc;
#[cfg(target_os = "macos")]
mod objc_msg;
#[cfg(target_os = "macos")]
mod objc_str;
#[cfg(target_os = "macos")]
mod preferences;
#[cfg(target_os = "macos")]
mod secure_mac;
#[cfg(target_os = "macos")]
mod text_input_mac;
#[cfg(target_os = "macos")]
mod text_input_mac_query;
#[cfg(target_os = "macos")]
mod text_input_ns;
#[cfg(target_os = "macos")]
mod view;
#[cfg(target_os = "macos")]
mod view_input;
#[cfg(target_os = "macos")]
mod window;
#[cfg(target_os = "macos")]
mod workspace;

/// `run` shows `app` in a native macOS window titled `title` with minimum content size `min_size`.
///
/// The function runs on the main thread and never returns. On operating systems other than macOS,
/// this call panics because AppKit exists only on macOS.
#[cfg(target_os = "macos")]
pub fn run(app: App, title: &str, min_size: Size) -> ! {
    run_with_text_scale(app, title, min_size, |_| {})
}

/// `run` shows `app` in a native macOS window titled `title` with minimum content size `min_size`.
///
/// The function runs on the main thread and never returns. On operating systems other than macOS,
/// this call panics because AppKit exists only on macOS.
#[cfg(not(target_os = "macos"))]
pub fn run(_app: App, _title: &str, _min_size: Size) -> ! {
    panic!("ofw-mac runs only on macOS")
}

/// Run as in [`run`], calling `save` on the main thread after each change to the View text size.
///
/// The caller owns storage. Pass the saved factor to [`ofw_ui::TextSizeAction::Restore`]
/// and apply it with [`ofw_ui::Theme::with_text_size_action`] before constructing the app.
/// Like [`run`], this panics outside macOS.
pub fn run_with_text_scale(
    app: App,
    title: &str,
    min_size: Size,
    save: impl Fn(f32) + 'static,
) -> ! {
    #[cfg(target_os = "macos")]
    {
        app::run(app, title, min_size, save)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, title, min_size, save);
        panic!("ofw-mac runs only on macOS")
    }
}
