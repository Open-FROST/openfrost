//! This crate runs OpenFROST Wallet in a native macOS AppKit window.
//!
//! Pure translation functions build on every target so tests verify key codes, modifier masks,
//! coordinates, display scaling, text input state and menus without opening a window. AppKit and
//! CoreGraphics calls compile only on macOS.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]
#![warn(missing_docs)]

pub mod events;
mod keycodes;

#[cfg(target_os = "macos")]
pub(crate) mod cg;
#[cfg(target_os = "macos")]
pub(crate) mod objc;
