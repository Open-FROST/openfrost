//! This module encodes and decodes hex, with two digits for each byte.

use crate::CodecError;

/// These are the digits encoding writes, so encoded text is always lowercase.
const DIGITS: &[u8; 16] = b"0123456789abcdef";

/// This is how many digits encode one byte.
const DIGITS_PER_BYTE: usize = 2;

/// This is how many bits one hex digit holds.
const DIGIT_BITS: u32 = 4;

/// This keeps the low digit of a byte.
const LOW_DIGIT: u8 = 0x0f;

/// This is the value of the first letter digit, `a` or `A`.
const FIRST_LETTER_VALUE: u8 = 10;

/// `encode` writes each byte as two lowercase hex digits, high digit first.
///
/// # Panics
///
/// `encode` panics when the text would need more than `isize::MAX` bytes, the most a `String`
/// holds. Only a slice of over `isize::MAX / 2` bytes needs that much.
pub fn encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * DIGITS_PER_BYTE);
    for &byte in bytes {
        text.push(digit_char(byte >> DIGIT_BITS));
        text.push(digit_char(byte & LOW_DIGIT));
    }
    text
}

/// `decode` reads hex digits in either case, two per byte, and refuses anything else.
///
/// A character outside `0-9`, `a-f` and `A-F` gives [`CodecError::InvalidChar`] at the first such
/// character, even in a text of odd length. A text of only digits but an odd number of them gives
/// [`CodecError::OddLength`].
pub fn decode(text: &str) -> Result<Vec<u8>, CodecError> {
    let digits = text.as_bytes();
    let (pairs, rest) = digits.as_chunks::<DIGITS_PER_BYTE>();
    let mut bytes = Vec::with_capacity(pairs.len());
    for (index, &[high, low]) in pairs.iter().enumerate() {
        let at = index * DIGITS_PER_BYTE;
        bytes.push((value(high, at)? << DIGIT_BITS) | value(low, at + 1)?);
    }
    if let [last] = rest {
        value(*last, digits.len() - 1)?;
        return Err(CodecError::OddLength);
    }
    Ok(bytes)
}

/// This gives the character for a digit's value, which must be under 16.
fn digit_char(value: u8) -> char {
    char::from(DIGITS[usize::from(value)])
}

/// This gives the value of the hex digit at offset `at`.
fn value(digit: u8, at: usize) -> Result<u8, CodecError> {
    match digit {
        b'0'..=b'9' => Ok(digit - b'0'),
        b'a'..=b'f' => Ok(digit - b'a' + FIRST_LETTER_VALUE),
        b'A'..=b'F' => Ok(digit - b'A' + FIRST_LETTER_VALUE),
        _ => Err(CodecError::InvalidChar { at }),
    }
}
