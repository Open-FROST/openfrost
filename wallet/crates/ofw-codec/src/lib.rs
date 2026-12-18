//! This crate encodes and decodes hex and base64, strictly.
//!
//! The wallet decodes cookies and keys with these codecs, so decoding is strict.
//! [`hex::decode`] accepts digits in either case and nothing else. [`base64::decode`] accepts only
//! the standard alphabet of RFC 4648 with its `=` padding, so each byte string has exactly one
//! base64 text. It refuses whitespace, missing or extra padding, and spare bits that aren't zero.
//! Encoding writes lowercase hex and padded base64.
//!
//! Decoding never allocates more bytes than its input holds, so the limit on the input also
//! limits the output.
//!
//! [`base64::encode_into`] writes base64 straight into a caller's writer through a four-byte
//! `Secret` block. Unit tests watch that block through `ofw-secret`'s drop hook on both normal
//! completion and writer failure.
//! [`base64::decode_secret`] checks the full input before writing into a fixed wiping buffer.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod base64;
pub mod hex;

use std::fmt;

/// This is why a text couldn't be decoded.
///
/// A character outside the alphabet comes first, wherever the character sits. Base64's `=` isn't
/// such a character, so a misplaced `=` gives [`CodecError::BadPadding`]. A decoder checks the
/// text's length and padding only after every character passes, and checks the spare bits last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecError {
    /// The text holds a character outside the codec's alphabet, such as whitespace.
    InvalidChar {
        /// This is the offset of the first such character, in bytes from the text's start.
        at: usize,
    },
    /// The hex text has an odd number of digits, so its last byte is half missing.
    OddLength,
    /// The base64 text's `=` padding is missing, too long, or comes before the text's end.
    BadPadding,
    /// The base64 text's last symbol sets a bit after the last whole byte. Another text with the
    /// same bytes would then decode, so the decoder refuses the text.
    NonZeroTrailingBits,
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidChar { at } => {
                write!(f, "the character at byte {at} isn't in the alphabet")
            }
            Self::OddLength => f.write_str("hex needs an even number of digits"),
            Self::BadPadding => f.write_str("the `=` padding is missing, too long or out of place"),
            Self::NonZeroTrailingBits => {
                f.write_str("the spare bits after the last byte aren't zero")
            }
        }
    }
}

impl std::error::Error for CodecError {}
