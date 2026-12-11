//! Shared offline certificate generation and loopback TLS server helpers for integration tests.

#![allow(dead_code)]

#[cfg(target_os = "macos")]
pub mod cert_gen;
#[cfg(target_os = "macos")]
pub mod der_enc;
#[cfg(target_os = "macos")]
pub mod keys;
#[cfg(target_os = "macos")]
pub mod server;
#[cfg(target_os = "macos")]
pub mod server_ffi;
