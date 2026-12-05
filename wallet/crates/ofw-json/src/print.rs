//! This module prints a value as compact JSON.

use std::fmt::{self, Display, Formatter, Write};

use crate::Value;

/// U+2028 and U+2029 can't stand unescaped in a JavaScript string before ES2019, and some tools
/// split lines at them, so they print escaped.
const LINE_SEPARATOR: char = '\u{2028}';
const PARAGRAPH_SEPARATOR: char = '\u{2029}';

/// A value prints as compact JSON, with no whitespace between tokens and an object's members in
/// their order. A string escapes `"` and `\`, every control character as lowercase `\u00xx`, and
/// U+2028 and U+2029 as `\u2028` and `\u2029`. Every other character prints as itself.
///
/// A value with no repeated key prints as text that parses back to an equal value, within the
/// limits. The text matches the parsed input when the input was already in the printer's own
/// spelling. Extra whitespace, other escapes, uppercase hex, raw control characters, U+2028 and
/// U+2029 print in the printer's spelling instead. A built object that repeats a key prints both
/// members, and `parse` refuses the result.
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

/// This writes a string between quotes, with the escapes [`Value`]'s `Display` describes.
fn write_string(f: &mut Formatter<'_>, text: &str) -> fmt::Result {
    f.write_char('"')?;
    for character in text.chars() {
        match character {
            '"' => f.write_str("\\\"")?,
            '\\' => f.write_str("\\\\")?,
            LINE_SEPARATOR | PARAGRAPH_SEPARATOR => write!(f, "\\u{:04x}", u32::from(character))?,
            _ if character.is_control() => write!(f, "\\u{:04x}", u32::from(character))?,
            _ => f.write_char(character)?,
        }
    }
    f.write_char('"')
}
