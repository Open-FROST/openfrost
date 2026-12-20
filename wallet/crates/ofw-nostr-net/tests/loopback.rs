//! Exercise the driver with an in-process TLS server on loopback.
#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn, clippy::undocumented_unsafe_blocks)]

#[path = "../../ofw-tls/tests/common/mod.rs"]
mod common;
mod connection;
mod faults;
mod pool;
mod pump;
mod races;
mod relay;
