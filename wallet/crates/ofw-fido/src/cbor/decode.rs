//! A decoder that accepts only CTAP 2.1's canonical CBOR, with design 24's bounds.

use core::cmp::Ordering;
use core::fmt;

use super::value::Value;

/// The deepest nesting of maps and arrays that CTAP 2.1 allows (section 8).
pub(crate) const MAX_DEPTH: usize = 4;

const MAJOR_UNSIGNED: u8 = 0;
const MAJOR_NEGATIVE: u8 = 1;
const MAJOR_BYTES: u8 = 2;
const MAJOR_TEXT: u8 = 3;
const MAJOR_ARRAY: u8 = 4;
const MAJOR_TAG: u8 = 6;
const MAJOR_SIMPLE: u8 = 7;

const INFO_ONE_BYTE: u8 = 24;
const INFO_TWO_BYTES: u8 = 25;
const INFO_FOUR_BYTES: u8 = 26;
const INFO_EIGHT_BYTES: u8 = 27;
const INFO_INDEFINITE: u8 = 31;

const SIMPLE_FALSE: u8 = 20;
const SIMPLE_TRUE: u8 = 21;
const SIMPLE_NULL: u8 = 22;
const SIMPLE_UNDEFINED: u8 = 23;

/// This enum names why a CBOR item broke CTAP 2.1's canonical form or design 24's bounds.
///
/// An error never carries the bytes it refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CborError {
    /// The input ends inside an item.
    Truncated,
    /// Bytes follow the one item that the input holds.
    TrailingBytes,
    /// An integer or a length isn't in its shortest form.
    NotShortest,
    /// An item has an indefinite length, or a break code stands alone.
    Indefinite,
    /// The input holds a tag.
    Tag,
    /// The input holds a float, or a simple value other than false, true, null and undefined.
    Unsupported,
    /// An item uses additional information 28, 29 or 30, which CBOR reserves.
    Reserved,
    /// Maps and arrays nest deeper than four levels.
    TooDeep,
    /// A map key isn't an integer, a byte string or a text string.
    KeyType,
    /// Map keys aren't in canonical order, or a key repeats.
    KeyOrder,
    /// A text string isn't valid UTF-8.
    Utf8,
}

impl fmt::Display for CborError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            CborError::Truncated => "the CBOR ends inside an item",
            CborError::TrailingBytes => "bytes follow the CBOR item",
            CborError::NotShortest => "a CBOR integer or length isn't in its shortest form",
            CborError::Indefinite => "a CBOR item has an indefinite length",
            CborError::Tag => "the CBOR holds a tag",
            CborError::Unsupported => "the CBOR holds a float or an unsupported simple value",
            CborError::Reserved => "the CBOR uses a reserved encoding",
            CborError::TooDeep => "the CBOR nests deeper than four levels",
            CborError::KeyType => "a CBOR map key isn't an integer or a string",
            CborError::KeyOrder => "CBOR map keys aren't in canonical order",
            CborError::Utf8 => "a CBOR text string isn't valid UTF-8",
        })
    }
}

impl std::error::Error for CborError {}

/// Decodes exactly one item that fills `input`.
pub(crate) fn decode(input: &[u8]) -> Result<Value<'_>, CborError> {
    let (value, used) = decode_prefix(input)?;
    if used != input.len() {
        return Err(CborError::TrailingBytes);
    }
    Ok(value)
}

/// Decodes one item from the start of `input` and returns it with the number of bytes it used.
pub(crate) fn decode_prefix(input: &[u8]) -> Result<(Value<'_>, usize), CborError> {
    let mut reader = Reader { input, pos: 0 };
    let value = reader.item(0)?;
    Ok((value, reader.pos))
}

/// Orders two encoded keys as CTAP 2.1 section 8 says: major type, then length, then bytes.
fn canonical_order(a: &[u8], b: &[u8]) -> Ordering {
    let major = |key: &[u8]| key.first().map(|byte| byte >> 5);
    major(a)
        .cmp(&major(b))
        .then(a.len().cmp(&b.len()))
        .then(a.cmp(b))
}

struct Reader<'a> {
    input: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn remaining(&self) -> usize {
        self.input.len() - self.pos
    }

    fn take(&mut self, len: u64) -> Result<&'a [u8], CborError> {
        let len = usize::try_from(len).map_err(|_| CborError::Truncated)?;
        if len > self.remaining() {
            return Err(CborError::Truncated);
        }
        let bytes = &self.input[self.pos..self.pos + len];
        self.pos += len;
        Ok(bytes)
    }

    fn byte(&mut self) -> Result<u8, CborError> {
        Ok(self.take(1)?[0])
    }

    fn item(&mut self, depth: usize) -> Result<Value<'a>, CborError> {
        let initial = self.byte()?;
        let (major, info) = (initial >> 5, initial & 0x1f);
        if major == MAJOR_SIMPLE {
            return simple(info);
        }
        if major == MAJOR_TAG {
            return Err(CborError::Tag);
        }
        if info == INFO_INDEFINITE {
            return Err(CborError::Indefinite);
        }
        let argument = self.argument(info)?;
        match major {
            MAJOR_UNSIGNED => Ok(Value::Unsigned(argument)),
            MAJOR_NEGATIVE => Ok(Value::Negative(argument)),
            MAJOR_BYTES => Ok(Value::Bytes(self.take(argument)?)),
            MAJOR_TEXT => {
                let bytes = self.take(argument)?;
                core::str::from_utf8(bytes)
                    .map(Value::Text)
                    .map_err(|_| CborError::Utf8)
            }
            MAJOR_ARRAY => self.array(argument, depth + 1),
            // Tags and simple values returned above, so only major type 5, a map, is left.
            _ => self.map(argument, depth + 1),
        }
    }

    /// Reads the argument that `info` announces, refusing any form longer than needed.
    fn argument(&mut self, info: u8) -> Result<u64, CborError> {
        let (len, floor) = match info {
            0..=23 => return Ok(u64::from(info)),
            INFO_ONE_BYTE => (1, 24),
            INFO_TWO_BYTES => (2, 0x100),
            INFO_FOUR_BYTES => (4, 0x1_0000),
            INFO_EIGHT_BYTES => (8, 0x1_0000_0000),
            _ => return Err(CborError::Reserved),
        };
        let value = self
            .take(len)?
            .iter()
            .fold(0u64, |acc, &byte| (acc << 8) | u64::from(byte));
        if value < floor {
            return Err(CborError::NotShortest);
        }
        Ok(value)
    }

    fn array(&mut self, count: u64, depth: usize) -> Result<Value<'a>, CborError> {
        if depth > MAX_DEPTH {
            return Err(CborError::TooDeep);
        }
        // Each item takes at least one byte, so a count past the input is refused before any
        // allocation.
        let count = self.bounded(count, 1)?;
        let mut items = Vec::with_capacity(count);
        for _ in 0..count {
            items.push(self.item(depth)?);
        }
        Ok(Value::Array(items))
    }

    fn map(&mut self, count: u64, depth: usize) -> Result<Value<'a>, CborError> {
        if depth > MAX_DEPTH {
            return Err(CborError::TooDeep);
        }
        let count = self.bounded(count, 2)?;
        let mut entries = Vec::with_capacity(count);
        let mut previous: Option<&'a [u8]> = None;
        for _ in 0..count {
            let start = self.pos;
            let key = self.item(depth)?;
            if !matches!(
                key,
                Value::Unsigned(_) | Value::Negative(_) | Value::Bytes(_) | Value::Text(_)
            ) {
                return Err(CborError::KeyType);
            }
            let encoded = &self.input[start..self.pos];
            if previous.is_some_and(|prev| canonical_order(prev, encoded) != Ordering::Less) {
                return Err(CborError::KeyOrder);
            }
            previous = Some(encoded);
            entries.push((key, self.item(depth)?));
        }
        Ok(Value::Map(entries))
    }

    /// Checks that `count` items of at least `min_bytes` bytes each fit in the rest of the input.
    fn bounded(&self, count: u64, min_bytes: u64) -> Result<usize, CborError> {
        let needed = count.checked_mul(min_bytes).ok_or(CborError::Truncated)?;
        if needed > self.remaining() as u64 {
            return Err(CborError::Truncated);
        }
        usize::try_from(count).map_err(|_| CborError::Truncated)
    }
}

/// Reads a major type 7 item: false, true, null or undefined. CTAP 2.1 sends only false and true,
/// and design 24 refuses floats and every other simple value.
fn simple(info: u8) -> Result<Value<'static>, CborError> {
    match info {
        SIMPLE_FALSE => Ok(Value::Bool(false)),
        SIMPLE_TRUE => Ok(Value::Bool(true)),
        SIMPLE_NULL => Ok(Value::Null),
        SIMPLE_UNDEFINED => Ok(Value::Undefined),
        28..=30 => Err(CborError::Reserved),
        INFO_INDEFINITE => Err(CborError::Indefinite),
        _ => Err(CborError::Unsupported),
    }
}
