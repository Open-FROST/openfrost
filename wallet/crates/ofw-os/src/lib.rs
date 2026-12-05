//! This crate holds the wallet's calls into the operating system, declared by hand.
//!
//! It is the one wallet crate that may use `unsafe` code, and every `unsafe` block carries a
//! `// SAFETY:` comment that says why its call is sound. [`random_bytes`] reads the OS's
//! randomness.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]
#![warn(missing_docs)]

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
compile_error!("ofw-os runs on macOS and Linux, which both have getentropy(2)");

mod random;

pub use random::random_bytes;
