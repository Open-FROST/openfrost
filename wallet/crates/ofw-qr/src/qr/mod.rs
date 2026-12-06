//! This module encodes text as the modules of a QR code.

use std::fmt;

pub(crate) mod bits;
pub(crate) mod gf;
pub(crate) mod interleave;
pub(crate) mod rs;
pub(crate) mod tables;

/// The four error-correction levels of ISO/IEC 18004.
///
/// Higher levels add more Reed-Solomon parity bytes and cut payload capacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EcLevel {
    /// Low recovery (about 7 percent of codewords).
    L,
    /// Medium recovery (about 15 percent of codewords).
    M,
    /// Quartile recovery (about 25 percent of codewords).
    Q,
    /// High recovery (about 30 percent of codewords).
    H,
}

/// Reasons that encoding a QR code fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QrEncodeError {
    /// The input exceeds the capacity of version 40 at the requested level.
    TooLong,
    /// The minimum version falls outside the valid range 1 to 40.
    BadVersion,
}

impl fmt::Display for QrEncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => f.write_str("input exceeds QR code capacity"),
            Self::BadVersion => f.write_str("QR version must fall between 1 and 40"),
        }
    }
}

impl std::error::Error for QrEncodeError {}
