//! This module reads JSON's tokens, which are whitespace, punctuation, strings, numbers and the
//! literal words. The parser in `parse.rs` puts the tokens together into values.

use crate::value::{Number, Value};
use crate::{ErrorKind, JsonError};

/// These bound the high, or leading, half of a UTF-16 surrogate pair.
const HIGH_SURROGATE_FIRST: u32 = 0xD800;
const HIGH_SURROGATE_LAST: u32 = 0xDBFF;
/// These bound the low, or trailing, half of a UTF-16 surrogate pair.
const LOW_SURROGATE_FIRST: u32 = 0xDC00;
const LOW_SURROGATE_LAST: u32 = 0xDFFF;
/// This is the first code point a surrogate pair encodes.
const SUPPLEMENTARY_FIRST: u32 = 0x1_0000;
/// This is how many bits of the code point each half of a surrogate pair carries.
const SURROGATE_BITS: u32 = 10;
/// Bytes below this value are control characters, which a string must escape.
const FIRST_PRINTABLE: u8 = 0x20;
/// An escape takes at least its backslash and one more byte.
const ESCAPE_MIN_LEN: usize = 2;

/// This is a position in the input, which only moves forward.
pub(crate) struct Cursor<'a> {
    /// This is the whole input, already checked as UTF-8.
    text: &'a str,
    /// This is the offset of the next byte to read. It never passes `text.len()`.
    pos: usize,
}

impl<'a> Cursor<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self { text, pos: 0 }
    }

    pub(crate) fn at_end(&self) -> bool {
        self.pos >= self.text.len()
    }

    pub(crate) fn peek(&self) -> Option<u8> {
        self.rest().first().copied()
    }

    /// This steps past the next byte, once the caller has seen the byte through `peek`.
    pub(crate) fn bump(&mut self) {
        if !self.at_end() {
            self.pos += 1;
        }
    }

    /// This steps past the byte when the byte comes next, and says whether the byte came.
    pub(crate) fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        if found {
            self.pos += 1;
        }
        found
    }

    pub(crate) fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    /// This gives an error of the kind at the current position.
    pub(crate) fn error(&self, kind: ErrorKind) -> JsonError {
        JsonError {
            offset: self.pos,
            kind,
        }
    }

    /// This reads a string, a number, `true`, `false` or `null`. Any other byte is a syntax
    /// error.
    pub(crate) fn scalar(&mut self) -> Result<Value, JsonError> {
        match self.peek() {
            Some(b'"') => self.string().map(Value::String),
            Some(b't') => self.literal("true", Value::Bool(true)),
            Some(b'f') => self.literal("false", Value::Bool(false)),
            Some(b'n') => self.literal("null", Value::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => Err(self.error(ErrorKind::Syntax)),
        }
    }

    /// This reads a string from its opening quote, and decodes its escapes. The string's buffer
    /// takes the raw text's length once, which bounds the decoded text, so it never grows.
    pub(crate) fn string(&mut self) -> Result<String, JsonError> {
        self.pos += 1;
        let mut decoded = String::with_capacity(self.raw_string_len());
        self.string_body(&mut |part| decoded.push_str(part))?;
        Ok(decoded)
    }

    pub(crate) fn string_body(&mut self, emit: &mut dyn FnMut(&str)) -> Result<(), JsonError> {
        loop {
            let start = self.pos;
            while self.peek().is_some_and(plain) {
                self.pos += 1;
            }
            emit(self.since(start)?);
            match self.peek() {
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(());
                }
                Some(b'\\') => emit_escape(self.escape()?, &mut [0; char::MAX_LEN_UTF8], emit),
                _ => return Err(self.error(ErrorKind::Syntax)),
            }
        }
    }

    /// This gives the length of a string's raw text, from the cursor to the closing quote or to
    /// the first byte that ends the string early. Every escape decodes to fewer bytes than it
    /// takes, so the decoded text is never longer.
    fn raw_string_len(&self) -> usize {
        let rest = self.rest();
        let mut len = 0;
        while let Some(&byte) = rest.get(len) {
            match byte {
                b'\\' => len += ESCAPE_MIN_LEN,
                _ if plain(byte) => len += 1,
                _ => break,
            }
        }
        len.min(rest.len())
    }

    /// This decodes one escape, from its backslash.
    fn escape(&mut self) -> Result<char, JsonError> {
        let start = self.pos;
        self.pos += 1;
        let decoded = match self.peek() {
            Some(b'"') => '"',
            Some(b'\\') => '\\',
            Some(b'/') => '/',
            Some(b'b') => '\u{8}',
            Some(b'f') => '\u{c}',
            Some(b'n') => '\n',
            Some(b'r') => '\r',
            Some(b't') => '\t',
            Some(b'u') => {
                self.pos += 1;
                return self.unicode(start);
            }
            _ => return Err(self.error(ErrorKind::Syntax)),
        };
        self.pos += 1;
        Ok(decoded)
    }

    /// This decodes a `\u` escape from its hex digits, with the low half that must follow a high
    /// surrogate. A lone half is reported at `start`, the escape's backslash.
    fn unicode(&mut self, start: usize) -> Result<char, JsonError> {
        let lone = JsonError {
            offset: start,
            kind: ErrorKind::LoneSurrogate,
        };
        let code = match self.hex4()? {
            high @ HIGH_SURROGATE_FIRST..=HIGH_SURROGATE_LAST => {
                if !self.rest().starts_with(b"\\u") {
                    return Err(lone);
                }
                self.pos += 2;
                let low = self.hex4()?;
                if !(LOW_SURROGATE_FIRST..=LOW_SURROGATE_LAST).contains(&low) {
                    return Err(lone);
                }
                let high_bits = (high - HIGH_SURROGATE_FIRST) << SURROGATE_BITS;
                SUPPLEMENTARY_FIRST + high_bits + (low - LOW_SURROGATE_FIRST)
            }
            LOW_SURROGATE_FIRST..=LOW_SURROGATE_LAST => return Err(lone),
            code => code,
        };
        char::from_u32(code).ok_or(lone)
    }

    /// This reads the four hex digits of a `\u` escape.
    fn hex4(&mut self) -> Result<u32, JsonError> {
        let mut code = 0;
        for _ in 0..4 {
            let digit = self
                .peek()
                .and_then(|byte| char::from(byte).to_digit(16))
                .ok_or_else(|| self.error(ErrorKind::Syntax))?;
            code = code * 16 + digit;
            self.pos += 1;
        }
        Ok(code)
    }

    /// This reads a number, and keeps the number's text.
    fn number(&mut self) -> Result<Value, JsonError> {
        let start = self.pos;
        self.eat(b'-');
        if self.eat(b'0') {
            if self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                return Err(self.error(ErrorKind::Syntax));
            }
        } else {
            self.digits()?;
        }
        if self.eat(b'.') {
            self.digits()?;
        }
        if self.eat(b'e') || self.eat(b'E') {
            if !self.eat(b'+') {
                self.eat(b'-');
            }
            self.digits()?;
        }
        let text = self.since(start)?.to_owned();
        Ok(Value::Number(Number::from_text(text)))
    }

    /// This reads one or more decimal digits.
    fn digits(&mut self) -> Result<(), JsonError> {
        let start = self.pos;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.pos += 1;
        }
        if self.pos == start {
            return Err(self.error(ErrorKind::Syntax));
        }
        Ok(())
    }

    /// This reads `true`, `false` or `null` byte by byte, so an error points at the first wrong
    /// byte, or at the end of the input.
    fn literal(&mut self, word: &str, value: Value) -> Result<Value, JsonError> {
        for &expected in word.as_bytes() {
            if !self.eat(expected) {
                return Err(self.error(ErrorKind::Syntax));
            }
        }
        Ok(value)
    }

    fn rest(&self) -> &'a [u8] {
        self.text.as_bytes().get(self.pos..).unwrap_or_default()
    }

    /// This gives the text from `start` to the current position. Both ends sit next to an ASCII
    /// byte or at an end of the input, so they always fall on a character boundary.
    fn since(&self, start: usize) -> Result<&'a str, JsonError> {
        self.text
            .get(start..self.pos)
            .ok_or_else(|| self.error(ErrorKind::Syntax))
    }
}

/// This says whether a string holds the byte as itself, with no escape. Every byte of a multibyte
/// character is plain.
fn plain(byte: u8) -> bool {
    byte >= FIRST_PRINTABLE && byte != b'"' && byte != b'\\'
}

fn emit_escape(c: char, scratch: &mut [u8; char::MAX_LEN_UTF8], emit: &mut dyn FnMut(&str)) {
    // A streaming sink can unwind while it holds plaintext from a secret field.
    struct Scratch<'a>(&'a mut [u8]);
    impl Drop for Scratch<'_> {
        fn drop(&mut self) {
            ofw_secret::wipe(self.0);
        }
    }
    let guard = Scratch(scratch);
    emit(c.encode_utf8(guard.0));
}

#[test]
fn escape_scratch_wipes_after_delivery_and_unwind() {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    let mut scratch = [0; char::MAX_LEN_UTF8];
    emit_escape('🌊', &mut scratch, &mut |s| assert_eq!(s, "🌊"));
    assert_eq!(scratch, [0; char::MAX_LEN_UTF8]);
    let result = catch_unwind(AssertUnwindSafe(|| {
        emit_escape('🌊', &mut scratch, &mut |_| panic!("sink failure"));
    }));
    assert!(result.is_err());
    assert_eq!(scratch, [0; char::MAX_LEN_UTF8]);
}

/// Read one JSON string escape starting at the leading backslash.
/// Return its scalar and byte length, or nothing for a missing or invalid escape.
/// This lets input fields scan incomplete text without building a JSON value.
pub fn decode_escape(input: &str) -> Option<(char, usize)> {
    if !input.starts_with('\\') {
        return None;
    }
    let mut cursor = Cursor::new(input);
    Some((cursor.escape().ok()?, cursor.pos))
}
