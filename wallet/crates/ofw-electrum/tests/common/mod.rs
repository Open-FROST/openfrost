//! Shared offline certificate, TLS server and Electrum mock server helpers for loopback tests.

#![allow(dead_code)]

#[cfg(target_os = "macos")]
pub mod cert_gen;
#[cfg(target_os = "macos")]
pub mod der_enc;
pub mod electrum_server;
#[cfg(target_os = "macos")]
pub mod keys;
#[cfg(target_os = "macos")]
pub mod pin_store;
#[cfg(target_os = "macos")]
pub mod tls_io;
#[cfg(target_os = "macos")]
pub mod tls_server;
