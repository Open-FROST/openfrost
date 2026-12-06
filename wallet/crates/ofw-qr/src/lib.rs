//! This crate carries messages between the wallet and offline signers as animated QR codes.
//!
//! - [`ur`] encodes and decodes uniform resources (BCR-2020-005), with fountain-coded parts
//!   (BCR-2024-001), for `ur:frost-envelope` and `ur:crypto-psbt`.
//! - [`qr`] encodes text as a QR code's modules, for `ofw-raster` to draw.
//! - [`scan`] reads QR codes from grayscale camera frames.
//!
//! Every input here comes from a camera or another device, so every parser bounds its lengths,
//! counts and work before it allocates, and never panics on input. The crate holds no secret and
//! draws no randomness.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable,
        clippy::todo,
        clippy::unimplemented
    )
)]

pub mod qr;
pub mod scan;
pub mod ur;
