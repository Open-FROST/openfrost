//! This crate parses and prints JSON (RFC 8259), with limits on the input's size, values and
//! nesting.
//!
//! The wallet reads JSON from Electrum servers, Bitcoin Core and files, and trusts none of those
//! sources. [`parse`] checks the input's length against [`Limits::max_bytes`] before it parses a
//! single byte. It counts each value against [`Limits::max_values`] before it reads the value,
//! so a long run of small values can't make memory grow past that limit. It keeps open arrays
//! and objects on an explicit stack in place of recursion, so under the default limits, input
//! nested 100,000 deep fails with [`ErrorKind::TooDeep`] and never overflows the stack.
//! [`Limits::max_depth`] explains why the depth limit never goes past 256. It refuses duplicate
//! keys and lone surrogates, which RFC 8259 permits but which parsers read in different ways,
//! along with invalid UTF-8 and data after the value.
//!
//! [`Value`] keeps an object's members in their order, and [`Number`] keeps a number's text, so
//! an amount such as `0.00012345` reaches the caller with every digit. A value prints as compact
//! JSON through [`Display`](std::fmt::Display), so `value.to_string()` gives the JSON text. A
//! parsed value never prints longer than its input, so the text parses back within the same
//! limits.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod cursor;
mod parse;
mod print;
mod value;

use std::fmt;

pub use cursor::decode_escape;
pub use parse::{parse, parse_extract};
pub use print::Quoted;
pub use value::{Number, Value};

/// This is the default for [`Limits::max_bytes`], 16 MiB.
const DEFAULT_MAX_BYTES: usize = 16 * 1024 * 1024;

/// This is the default for [`Limits::max_values`], 2^20.
const DEFAULT_MAX_VALUES: usize = 1 << 20;

/// This is the default for [`Limits::max_depth`].
const DEFAULT_MAX_DEPTH: usize = 64;

/// This is the deepest nesting [`parse`] accepts, whatever [`Limits::max_depth`] says, so that
/// every parsed value is shallow enough to print, compare, clone and drop.
const MAX_DEPTH_CEILING: usize = 256;

/// These are the limits [`parse`] enforces on its input. The default allows 16 MiB, 2^20 values
/// and 64 levels.
///
/// Together, the limits bound the memory `parse` needs. On a 64-bit target, with every
/// reallocation counted as a copy, parsing needs at most about `max_bytes` for text, plus
/// `max_values` times 256 bytes, plus `max_depth` times 560 bytes, with `max_depth` taken as at
/// most 256. That is about 272 MiB at the defaults. The worst input measured at the defaults
/// peaked at about 130 MiB. It was one object with 2^20 - 1 members, because the object itself
/// counts as a value. The allocator's rounding of each number, string and key comes on top. A
/// caller that expects small replies should set smaller limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// This is the longest input `parse` accepts, in bytes. A longer input fails with
    /// [`ErrorKind::TooLarge`] before parsing starts.
    ///
    /// This limit bounds the text of the strings, keys and numbers that parsing keeps. Each one
    /// takes at most the length of its raw text, and the parser keeps one copy of each key, so
    /// text takes at most about `max_bytes`. [`Limits::max_values`] and [`Limits::max_depth`]
    /// bound the rest of the memory.
    pub max_bytes: usize,
    /// This is the most values `parse` accepts. Each number, string, `true`, `false`, `null`,
    /// array and object counts as one value, and an object's keys don't count. Input with more
    /// values fails with [`ErrorKind::TooLarge`] at the first value past the limit, before the
    /// parser allocates for that value. A member's key comes before its value, so the parser has
    /// already decoded and stored the key when it refuses the value.
    ///
    /// On a 64-bit target, a [`Value`] takes 32 bytes, and an object's member, its key and value,
    /// takes 56. A growing array or object doubles its buffer, and the allocator may copy the
    /// buffer, so the old and new buffers can briefly hold three slots per value. An open object
    /// also keeps its keys in a B-tree, with each member's place. With every reallocation counted
    /// as a copy, each value costs at most about 96 bytes in an array while parsing runs. In an
    /// object it costs about 234 bytes for keys in a typical order, and up to about 245 bytes for
    /// a key order that leaves the B-tree's nodes half empty, so the bound above takes 256. After
    /// parsing, a value costs 32 or 56 bytes.
    pub max_values: usize,
    /// This is the deepest nesting of arrays and objects `parse` accepts. A lone number or
    /// string has depth 0, and `[]` has depth 1. Deeper input fails with [`ErrorKind::TooDeep`].
    /// A value above 256 acts as 256.
    ///
    /// Reading the input never recurses, but printing, comparing, cloning and dropping a
    /// [`Value`] recurse once per level. `parse` drops the part of the value it has built when it
    /// fails, so even inside `parse`, a depth in the thousands could overflow the stack. The
    /// ceiling of 256 keeps that from happening on a thread with a normal stack. A thread with a
    /// small stack should set a smaller limit.
    ///
    /// Each open level also costs the parser memory that its members can't share. On a 64-bit
    /// target, an open array holds a 48-byte frame on the parser's stack, and an open object holds
    /// a frame and a 368-byte B-tree node from its first key, 416 bytes in all. While the stack
    /// grows, it can briefly hold three frames per level, or four at the first level, so a level
    /// costs at most about 560 bytes.
    pub max_depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_bytes: DEFAULT_MAX_BYTES,
            max_values: DEFAULT_MAX_VALUES,
            max_depth: DEFAULT_MAX_DEPTH,
        }
    }
}

/// This is why [`parse`] refused its input, and where.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JsonError {
    /// This is the byte offset in the input where the parser found the problem.
    pub offset: usize,
    /// This is the kind of problem.
    pub kind: ErrorKind,
}

/// This is the kind of problem [`parse`] found. Each kind's docs say where its offset points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Arrays and objects nest deeper than [`Limits::max_depth`]. The offset points at the
    /// bracket or brace that goes too deep.
    TooDeep,
    /// The input is longer than [`Limits::max_bytes`], and the offset is that limit. Or the
    /// input holds more values than [`Limits::max_values`], and the offset points where the first
    /// value past the limit starts, which may be the input's end.
    TooLarge,
    /// An object repeats a key, compared after escapes are decoded. The offset points at the
    /// repeated key's opening quote.
    DuplicateKey,
    /// The input isn't valid UTF-8. The offset points at the first byte of the invalid sequence.
    InvalidUtf8,
    /// A `\u` escape holds half of a UTF-16 surrogate pair without the other half. The offset
    /// points at the escape's backslash.
    LoneSurrogate,
    /// The input breaks JSON's grammar, or ends before its value ends. The offset points at the
    /// unexpected byte, or equals the input's length when the input ends early.
    Syntax,
    /// More than whitespace follows a complete value. The offset points at the first byte after
    /// the value that isn't whitespace.
    TrailingData,
}

impl ErrorKind {
    fn describe(self) -> &'static str {
        match self {
            Self::TooDeep => "the JSON nests deeper than the limit",
            Self::TooLarge => "the JSON is over the size or value limit",
            Self::DuplicateKey => "an object repeats a key",
            Self::InvalidUtf8 => "the JSON isn't valid UTF-8",
            Self::LoneSurrogate => "a string holds a lone surrogate",
            Self::Syntax => "the JSON has a syntax error",
            Self::TrailingData => "more data follows the value",
        }
    }
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}, at byte {}", self.kind.describe(), self.offset)
    }
}

impl std::error::Error for JsonError {}
