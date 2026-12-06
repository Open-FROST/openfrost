//! This crate holds the wallet's calls into the operating system, declared by hand, and its one
//! unsafe memory primitive.
//!
//! It is the one wallet crate that may use `unsafe` code, and every `unsafe` block carries a
//! `// SAFETY:` comment that says why its call is sound. `random_bytes` reads the OS's
//! randomness, and [`wipe`] overwrites a byte slice with zero using volatile writes.
//!
//! `random_bytes` exists on macOS and Linux only, which both have `getentropy(2)`. On any other
//! target, code that reads randomness through this crate fails to compile. [`wipe`] builds on
//! every target with the standard library. An app on another target can wipe its pixels while its
//! own entropy path stays its only source of randomness.

#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]
#![warn(missing_docs)]

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod random;
mod wipe;

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub use random::random_bytes;
pub use wipe::wipe;
