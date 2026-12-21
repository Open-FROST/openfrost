//! Convert the toolkit's sanitized tokens to plain speech on demand.
use std::borrow::Cow;

use super::{TOKEN_OPEN, TRUNCATED};

/// Keep spellings and speech together, in scalar order for the sanitizer.
const TOKENS: &[(char, &str, &str)] = &[
    ('\u{0000}', "U+0000", "null"),
    ('\u{0001}', "U+0001", "start of heading"),
    ('\u{0002}', "U+0002", "start of text"),
    ('\u{0003}', "U+0003", "end of text"),
    ('\u{0004}', "U+0004", "end of transmission"),
    ('\u{0005}', "U+0005", "enquiry"),
    ('\u{0006}', "U+0006", "acknowledge"),
    ('\u{0007}', "U+0007", "bell"),
    ('\u{0008}', "U+0008", "backspace"),
    ('\u{0009}', "U+0009", "horizontal tab"),
    ('\u{000A}', "LF", "line feed"),
    ('\u{000B}', "U+000B", "vertical tab"),
    ('\u{000C}', "U+000C", "form feed"),
    ('\u{000D}', "CR", "carriage return"),
    ('\u{000E}', "U+000E", "shift out"),
    ('\u{000F}', "U+000F", "shift in"),
    ('\u{0010}', "U+0010", "data link escape"),
    ('\u{0011}', "U+0011", "device control one"),
    ('\u{0012}', "U+0012", "device control two"),
    ('\u{0013}', "U+0013", "device control three"),
    ('\u{0014}', "U+0014", "device control four"),
    ('\u{0015}', "U+0015", "negative acknowledge"),
    ('\u{0016}', "U+0016", "synchronous idle"),
    ('\u{0017}', "U+0017", "end of transmission block"),
    ('\u{0018}', "U+0018", "cancel"),
    ('\u{0019}', "U+0019", "end of medium"),
    ('\u{001A}', "U+001A", "substitute"),
    ('\u{001B}', "U+001B", "escape"),
    ('\u{001C}', "U+001C", "file separator"),
    ('\u{001D}', "U+001D", "group separator"),
    ('\u{001E}', "U+001E", "record separator"),
    ('\u{001F}', "U+001F", "unit separator"),
    ('\u{005B}', "U+005B", "left square bracket"),
    ('\u{007F}', "U+007F", "delete"),
    ('\u{0080}', "U+0080", "padding character"),
    ('\u{0081}', "U+0081", "high octet preset"),
    ('\u{0082}', "U+0082", "break permitted here"),
    ('\u{0083}', "U+0083", "no break here"),
    ('\u{0084}', "U+0084", "index"),
    ('\u{0085}', "U+0085", "next line"),
    ('\u{0086}', "U+0086", "start of selected area"),
    ('\u{0087}', "U+0087", "end of selected area"),
    ('\u{0088}', "U+0088", "character tabulation set"),
    (
        '\u{0089}',
        "U+0089",
        "character tabulation with justification",
    ),
    ('\u{008A}', "U+008A", "line tabulation set"),
    ('\u{008B}', "U+008B", "partial line forward"),
    ('\u{008C}', "U+008C", "partial line backward"),
    ('\u{008D}', "U+008D", "reverse line feed"),
    ('\u{008E}', "U+008E", "single shift two"),
    ('\u{008F}', "U+008F", "single shift three"),
    ('\u{0090}', "U+0090", "device control string"),
    ('\u{0091}', "U+0091", "private use one"),
    ('\u{0092}', "U+0092", "private use two"),
    ('\u{0093}', "U+0093", "set transmit state"),
    ('\u{0094}', "U+0094", "cancel character"),
    ('\u{0095}', "U+0095", "message waiting"),
    ('\u{0096}', "U+0096", "start of guarded area"),
    ('\u{0097}', "U+0097", "end of guarded area"),
    ('\u{0098}', "U+0098", "start of string"),
    ('\u{0099}', "U+0099", "single graphic character introducer"),
    ('\u{009A}', "U+009A", "single character introducer"),
    ('\u{009B}', "U+009B", "control sequence introducer"),
    ('\u{009C}', "U+009C", "string terminator"),
    ('\u{009D}', "U+009D", "operating system command"),
    ('\u{009E}', "U+009E", "privacy message"),
    ('\u{009F}', "U+009F", "application program command"),
    ('\u{061C}', "U+061C ALM", "Arabic letter mark"),
    ('\u{200B}', "U+200B ZWSP", "zero width space"),
    ('\u{200C}', "U+200C ZWNJ", "zero width non-joiner"),
    ('\u{200D}', "U+200D ZWJ", "zero width joiner"),
    ('\u{200E}', "U+200E LRM", "left-to-right mark"),
    ('\u{200F}', "U+200F RLM", "right-to-left mark"),
    ('\u{2028}', "U+2028 LS", "line separator"),
    ('\u{2029}', "U+2029 PS", "paragraph separator"),
    ('\u{202A}', "U+202A LRE", "left-to-right embedding"),
    ('\u{202B}', "U+202B RLE", "right-to-left embedding"),
    ('\u{202C}', "U+202C PDF", "pop directional formatting"),
    ('\u{202D}', "U+202D LRO", "left-to-right override"),
    ('\u{202E}', "U+202E RLO", "right-to-left override"),
    ('\u{2060}', "U+2060 WJ", "word joiner"),
    ('\u{2066}', "U+2066 LRI", "left-to-right isolate"),
    ('\u{2067}', "U+2067 RLI", "right-to-left isolate"),
    ('\u{2068}', "U+2068 FSI", "first strong isolate"),
    ('\u{2069}', "U+2069 PDI", "pop directional isolate"),
    ('\u{FEFF}', "U+FEFF BOM", "byte order mark"),
];

pub(super) fn named(c: char) -> Option<&'static str> {
    TOKENS
        .binary_search_by_key(&c, |entry| entry.0)
        .ok()
        .map(|i| TOKENS[i].1)
}

/// Expand sanitized accessible names, values and announcements for speech.
///
/// Call this once, after escaping and truncation. A literal opening bracket has its
/// own token. Its expansion and the following text never enter the parser again.
/// Editable text and exact character ranges use their original display strings.
pub fn spoken_text(text: &str) -> Cow<'_, str> {
    if !text.contains(TOKEN_OPEN) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((piece, tail)) = rest.split_once(']') {
        rest = tail;
        let spoken = piece
            .rsplit_once(TOKEN_OPEN)
            .and_then(|(prefix, token)| expansion(token).map(|words| (prefix, words)));
        let Some((prefix, words)) = spoken else {
            out.push_str(piece);
            out.push(']');
            continue;
        };
        out.push_str(prefix);
        if !out.is_empty() && !out.ends_with(char::is_whitespace) {
            out.push(' ');
        }
        out.push_str(&words);
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            out.push(' ');
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

fn expansion(token: &str) -> Option<Cow<'static, str>> {
    if let Some((_, _, words)) = TOKENS.iter().find(|(_, name, _)| *name == token) {
        return Some(Cow::Borrowed(words));
    }
    let notice = TRUNCATED.trim_start().trim_matches(['[', ']']);
    if token == notice {
        return Some(Cow::Borrowed(notice));
    }
    code_point(token.strip_prefix("U+")?).map(Cow::Owned)
}

fn code_point(hex: &str) -> Option<String> {
    const DIGITS: [&str; 16] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "Alpha",
        "Bravo", "Charlie", "Delta", "Echo", "Foxtrot",
    ];
    const PADDED: usize = 4;
    const MAX_DIGITS: usize = 6;
    if !(PADDED..=MAX_DIGITS).contains(&hex.len())
        || (hex.len() > PADDED && hex.starts_with('0'))
        || hex.contains(|c: char| c.is_ascii_lowercase())
    {
        return None;
    }
    char::from_u32(u32::from_str_radix(hex, 16).ok()?)?;
    let mut words = String::from("Unicode U plus");
    for digit in hex.chars() {
        words.push(' ');
        words.push_str(DIGITS[digit.to_digit(16)? as usize]);
    }
    Some(words)
}
