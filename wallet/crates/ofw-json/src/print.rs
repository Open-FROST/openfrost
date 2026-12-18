//! This module prints a value as compact JSON.

use std::fmt::{self, Display, Formatter, Write};

use crate::Value;

/// Characters below this one are the control characters JSON requires a string to escape.
const FIRST_UNESCAPED: char = '\u{20}';

/// A value prints as compact JSON, with no whitespace between tokens and an object's members in
/// their order. A string escapes only what JSON requires: `"`, `\` and U+0000 to U+001F. Those
/// with a short escape, such as `\n`, take it, and the rest take lowercase `\u00xx`. Every other
/// character prints as itself, DEL, U+0080 to U+009F, U+2028 and U+2029 included.
///
/// So a parsed value never prints longer than its input. Each character prints in no more bytes
/// than the input spent on it, and the printer adds no whitespace. A value with no repeated key
/// prints as text that parses back to an equal value, within the same limits. The text matches
/// the parsed input when the input was already in the printer's own spelling. Extra whitespace,
/// other escapes and uppercase hex print in the printer's spelling instead. A built object that
/// repeats a key prints both members, and `parse` refuses the result.
impl Display for Value {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("null"),
            Self::Bool(true) => f.write_str("true"),
            Self::Bool(false) => f.write_str("false"),
            Self::Number(number) => f.write_str(number.as_str()),
            Self::String(text) => write_string(f, text),
            Self::Array(items) => write_list(f, ['[', ']'], items, |f, item| item.fmt(f)),
            Self::Object(members) => write_list(f, ['{', '}'], members, |f, (key, value)| {
                write_string(f, key)?;
                f.write_char(':')?;
                value.fmt(f)
            }),
        }
    }
}

/// This writes the items between the brackets, with a comma between each pair of items.
fn write_list<T>(
    f: &mut Formatter<'_>,
    [open, close]: [char; 2],
    items: &[T],
    mut write_item: impl FnMut(&mut Formatter<'_>, &T) -> fmt::Result,
) -> fmt::Result {
    f.write_char(open)?;
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            f.write_char(',')?;
        }
        write_item(f, item)?;
    }
    f.write_char(close)
}

/// A borrowed string printed with the same quotes and escapes as a JSON
/// string value. Formatting does not allocate an owned copy of the text.
pub struct Quoted<'a>(pub &'a str);

impl Display for Quoted<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write_string(f, self.0)
    }
}

/// This writes a string between quotes, with the escapes [`Value`]'s `Display` describes.
fn write_string(f: &mut Formatter<'_>, text: &str) -> fmt::Result {
    f.write_char('"')?;
    for character in text.chars() {
        match short_escape(character) {
            Some(escape) => f.write_str(escape)?,
            None if character < FIRST_UNESCAPED => write!(f, "\\u{:04x}", u32::from(character))?,
            None => f.write_char(character)?,
        }
    }
    f.write_char('"')
}

/// This gives the two-character escape JSON has for `character`, if it has one.
fn short_escape(character: char) -> Option<&'static str> {
    match character {
        '"' => Some("\\\""),
        '\\' => Some("\\\\"),
        '\u{8}' => Some("\\b"),
        '\t' => Some("\\t"),
        '\n' => Some("\\n"),
        '\u{c}' => Some("\\f"),
        '\r' => Some("\\r"),
        _ => None,
    }
}
