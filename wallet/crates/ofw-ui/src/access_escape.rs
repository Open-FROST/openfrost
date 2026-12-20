//! This module escapes untrusted labels for accessible names. Paint shows each character it can't
//! show faithfully as `◊`, so a right-to-left override and a zero-width space look the same.
//! Speech gets a token per character instead, such as `[U+202E RLO]`, so a listener can tell them
//! apart. `doc/design/wallet-accessibility.md` sets the tokens and the truncation notice.

use ofw_font::display_safe;

pub(crate) const MAX_NAME_CHARS: usize = 160;

/// Controls and line separators have a visible replacement even when they count
/// as whitespace. Check the source before an ellipsis can turn blanks into text.
pub(crate) fn label_space(c: char) -> bool {
    c.is_whitespace() && !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}')
}

fn label_source(raw: &str) -> &str {
    if raw.chars().all(label_space) {
        ""
    } else {
        raw
    }
}

pub(crate) fn paint_label(raw: &str, limit: usize) -> String {
    display_safe(label_source(raw), limit)
}

/// Give a blank label the same fallback as paint.
pub(crate) fn a11y_label(raw: &str, fallback: &str) -> String {
    let text = a11y_name("", raw, MAX_NAME_CHARS);
    if text.trim().is_empty() {
        fallback.to_string()
    } else {
        text
    }
}

/// `TRUNCATED` ends an accessible name whose label was cut to fit its cap. It is a token, so no
/// label can spell it: a label's own `[` is escaped.
pub(crate) const TRUNCATED: &str = " [label truncated, full sanitized label available]";

/// `display_safe` shows each character it can't show faithfully as this lozenge.
const LOZENGE: char = '\u{25CA}';

/// `TOKEN_OPEN` starts every token. A label's own `[` becomes the token `[U+005B]`, so each `[` in
/// a name starts a token the escaper made, and no label text can pass for one.
const TOKEN_OPEN: char = '[';

/// These characters get a name in their token. Every other escaped character gets its code point.
const NAMED: &[(char, &str)] = &[
    ('\n', "LF"),
    ('\r', "CR"),
    ('\u{061C}', "U+061C ALM"),
    ('\u{200B}', "U+200B ZWSP"),
    ('\u{200C}', "U+200C ZWNJ"),
    ('\u{200D}', "U+200D ZWJ"),
    ('\u{200E}', "U+200E LRM"),
    ('\u{200F}', "U+200F RLM"),
    ('\u{2028}', "U+2028 LS"),
    ('\u{2029}', "U+2029 PS"),
    ('\u{202A}', "U+202A LRE"),
    ('\u{202B}', "U+202B RLE"),
    ('\u{202C}', "U+202C PDF"),
    ('\u{202D}', "U+202D LRO"),
    ('\u{202E}', "U+202E RLO"),
    ('\u{2060}', "U+2060 WJ"),
    ('\u{2066}', "U+2066 LRI"),
    ('\u{2067}', "U+2067 RLI"),
    ('\u{2068}', "U+2068 FSI"),
    ('\u{2069}', "U+2069 PDI"),
    ('\u{FEFF}', "U+FEFF BOM"),
];

/// `a11y_name` joins the trusted `prefix` and the untrusted `label` into an accessible name of at
/// most `max_chars` Unicode scalars. Each character that paint shows as `◊` becomes a token such as
/// `[U+202E RLO]` or `[LF]`, and so does a literal `[`. The cap applies after escaping. A name too
/// long for it keeps whole characters and tokens and ends with [`TRUNCATED`], so no token loses
/// its closing bracket. A prefix that leaves no room for the notice is cut as well, and a cap
/// shorter than the notice cuts without one. The prefix holds no `[`, because the label could
/// close it into a token the name never held.
pub(crate) fn a11y_name(prefix: &str, label: &str, max_chars: usize) -> String {
    debug_assert!(
        !prefix.contains(TOKEN_OPEN),
        "the trusted prefix holds a `[`: {prefix}"
    );
    let label = label_source(label);
    let lead = prefix.chars().count();
    let pieces = escaped_pieces(label, max_chars.saturating_sub(lead));
    if lead + pieces.iter().map(|p| p.chars().count()).sum::<usize>() <= max_chars {
        return format!("{prefix}{}", pieces.concat());
    }
    let notice = if TRUNCATED.chars().count() <= max_chars {
        TRUNCATED
    } else {
        ""
    };
    let room = max_chars - notice.chars().count();
    let mut name: String = prefix.chars().take(room).collect();
    let mut used = name.chars().count();
    for piece in &pieces {
        used += piece.chars().count();
        if used > room {
            break;
        }
        name.push_str(piece);
    }
    name.push_str(notice);
    name
}

/// `escaped_pieces` escapes the first `limit + 1` characters of `label`, one piece per character.
/// Each piece holds at least one scalar, so the pieces show whether the label passes `limit`.
fn escaped_pieces(label: &str, limit: usize) -> Vec<String> {
    let raw: String = label.chars().take(limit.saturating_add(1)).collect();
    // `display_safe` maps each character to one character, so the two strings pair up.
    let shown = display_safe(&raw, usize::MAX);
    raw.chars()
        .zip(shown.chars())
        .map(|(c, s)| escape(c, s).unwrap_or_else(|| c.to_string()))
        .collect()
}

fn escape(c: char, shown: char) -> Option<String> {
    ((shown == LOZENGE && c != LOZENGE) || c == TOKEN_OPEN).then(|| token(c))
}

/// Table cells have a byte budget. Save a whole-token boundary for the ellipsis.
pub(crate) fn a11y_cell(raw: &str, bytes: usize, chars: usize) -> String {
    const ELLIPSIS: char = '…';
    let shown = display_safe(raw, bytes.min(chars).saturating_add(1));
    let mut text = String::new();
    let (mut cut, mut count) = (0, 0);
    for (c, s) in raw.chars().zip(shown.chars()) {
        if let Some(piece) = escape(c, s) {
            count += piece.len(); // Tokens are ASCII.
            text.push_str(&piece);
        } else {
            count += 1;
            text.push(c);
        }
        if count < chars && text.len() + ELLIPSIS.len_utf8() <= bytes {
            cut = text.len();
        } else if count > chars || text.len() > bytes {
            text.truncate(cut);
            if chars > 0 && ELLIPSIS.len_utf8() <= bytes {
                text.push(ELLIPSIS);
            }
            break;
        }
    }
    text.shrink_to_fit();
    text
}

fn token(c: char) -> String {
    match NAMED.iter().find(|(named, _)| *named == c) {
        Some((_, name)) => format!("[{name}]"),
        None => format!("[U+{:04X}]", u32::from(c)),
    }
}

#[cfg(test)]
#[path = "access_escape_tests.rs"]
mod tests;
