//! This module encodes bytes into a QR Code Model 2 symbol (ISO/IEC 18004).
//!
//! # Stages
//!
//! 1. Pick one segment mode, using numeric for digits, alphanumeric for the 45-character set, or
//!    byte mode otherwise. Upper-case UR parts fit alphanumeric mode.
//! 2. Pick the smallest version from `min_version` through 40 that fits the header and data.
//!    Because `min_version` is a floor, an animation caller keeps one size by passing the version
//!    that its longest part requires. Append the terminator, zero-bit alignment and alternating
//!    `0xEC` and `0x11` pad bytes.
//! 3. Split data codewords into blocks per ISO/IEC 18004 Table 9, compute Reed-Solomon parity over
//!    GF(256) with polynomial `0x11D` and interleave all codewords.
//! 4. Place finder, separator, alignment, timing, dark, format and version patterns, then fill
//!    remaining modules in zigzag order.
//! 5. Score all eight data masks under ISO/IEC 18004 section 7.8.3 and keep the lowest penalty,
//!    breaking ties toward the lower mask number. Rule 3 treats modules outside the symbol as
//!    light and counts each `1011101` core bordered by four light modules on either side once.
//!
//! # Limits
//!
//! QR Code Model 2 defines versions 1 through 40, so any `min_version` outside `1..=40` returns
//! [`QrEncodeError::BadVersion`]. Payloads exceeding version 40 at the requested level return
//! [`QrEncodeError::TooLong`]. The encoder omits ECI, Kanji, structured append and FNC1 modes.
//! [`QrCode::is_dark`] returns `false` for out-of-bounds coordinates.

use std::fmt;

pub(crate) mod bits;
pub(crate) mod format;
pub(crate) mod gf;
pub(crate) mod interleave;
pub(crate) mod mask;
pub(crate) mod matrix;
pub(crate) mod rs;
pub(crate) mod tables;

/// Light modules a drawer leaves on each side of a QR symbol.
pub const QUIET_ZONE: usize = 4;

/// The four error-correction levels of ISO/IEC 18004.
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

/// An encoded QR Code Model 2 symbol without its quiet zone.
#[derive(Clone, PartialEq, Eq)]
pub struct QrCode {
    version: u8,
    ec_level: EcLevel,
    mask: u8,
    size: usize,
    modules: Vec<bool>,
}

impl fmt::Debug for QrCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QrCode")
            .field("version", &self.version)
            .field("ec_level", &self.ec_level)
            .field("mask", &self.mask)
            .field("size", &self.size)
            .finish()
    }
}

impl QrCode {
    /// Encodes `data` into the smallest QR code from `min_version` upward at `ec_level`.
    ///
    /// `min_version` is a lower bound. To keep every frame of a UR animation one size, pass the
    /// version that the longest part in the animation requires.
    pub fn encode(
        data: &[u8],
        ec_level: EcLevel,
        min_version: u8,
    ) -> Result<QrCode, QrEncodeError> {
        let (version, mode) = bits::pick_version(data, ec_level, min_version)?;
        let data_codewords = bits::encode_data_codewords(data, version, ec_level, mode);
        let layout = tables::block_layout(version, ec_level);
        let interleaved = interleave::interleave(&data_codewords, layout);
        let mut base = matrix::Matrix::new(version);
        base.place_codewords(&interleaved);
        let (mask, modules) = mask::pick_best_mask(&base, ec_level);
        Ok(QrCode {
            version,
            ec_level,
            mask,
            size: base.size,
            modules,
        })
    }

    /// Returns the QR version, from 1 through 40.
    pub fn version(&self) -> u8 {
        self.version
    }

    /// Returns the module count along one side, excluding [`QUIET_ZONE`].
    pub fn size(&self) -> usize {
        self.size
    }

    /// Returns the error-correction level used for this symbol.
    pub fn ec_level(&self) -> EcLevel {
        self.ec_level
    }

    /// Returns the chosen mask pattern index, from 0 through 7.
    pub fn mask(&self) -> u8 {
        self.mask
    }

    /// Reports whether module `(x, y)` is dark, returning `false` outside the symbol.
    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        if x >= self.size || y >= self.size {
            return false;
        }
        self.modules
            .get(y * self.size + x)
            .copied()
            .unwrap_or(false)
    }
}
