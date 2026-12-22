//! This module escapes untrusted labels for accessible names. Paint shows each character it can't
//! show faithfully as `◊`, so a right-to-left override and a zero-width space look the same.
//! Speech gets a token per character instead, such as `[U+202E RLO]`, so a listener can tell them
//! apart. `doc/design/wallet-accessibility.md` sets the tokens and the truncation notice.

mod marks;

/// True when a scalar can supply visible content on its own in a required label.
pub fn is_label_content(c: char) -> bool {
    ofw_font::is_label_content(c) && !marks::contains(c)
}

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
    if limit == 0 {
        return String::new();
    }
    let mut safe = display_safe(label_source(raw), limit.saturating_add(1));
    if safe.chars().count() > limit {
        safe.truncate(complete_prefix(&safe, limit - 1).len());
        safe.push('…');
    }
    safe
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
    let notice = if TRUNCATED.len() <= max_chars {
        TRUNCATED
    } else {
        ""
    };
    bounded(prefix, label_source(label), usize::MAX, max_chars, notice)
}

/// Table cells also have a byte budget, including retained capacity.
pub(crate) fn a11y_cell(raw: &str, bytes: usize, chars: usize) -> String {
    const ELLIPSIS: &str = "…";
    let notice = if chars > 0 && ELLIPSIS.len() <= bytes {
        ELLIPSIS
    } else {
        ""
    };
    let mut text = bounded("", label_source(raw), bytes, chars, notice);
    text.shrink_to_fit();
    text
}

/// Keep room for the notice at a whole token and accent boundary.
/// Look past the next mark so the sanitizer cannot replace the mark with an ellipsis.
fn bounded(prefix: &str, raw: &str, bytes: usize, chars: usize, notice: &str) -> String {
    const LOOKAHEAD: usize = 2;
    let shown = display_safe(raw, bytes.min(chars).saturating_add(LOOKAHEAD));
    let prefix = prefix.chars().map(|c| (c, c));
    let room = chars - notice.chars().count();
    let mut text = String::new();
    let (mut cut, mut count) = (0, 0);
    let mut pieces = prefix.chain(raw.chars().zip(shown.chars())).peekable();
    while let Some((c, s)) = pieces.next() {
        if count == chars || text.len() == bytes {
            text.truncate(cut);
            text.push_str(notice);
            break;
        }
        count += push_piece(&mut text, c, s);
        let fits = count <= room && text.len() <= bytes - notice.len();
        if fits
            && pieces
                .peek()
                .is_none_or(|&(_, next)| !continues_label(next))
        {
            cut = text.len();
        } else if count > chars || text.len() > bytes {
            text.truncate(cut);
            text.push_str(notice);
            break;
        }
    }
    text
}

/// Write tokens directly into the result. All generated token text is ASCII.
pub(crate) fn push_piece(text: &mut String, c: char, shown: char) -> usize {
    use std::fmt::Write;
    if (shown != LOZENGE || c == LOZENGE) && c != TOKEN_OPEN {
        text.push(c);
        return 1;
    }
    let start = text.len();
    match NAMED.iter().find(|(named, _)| *named == c) {
        Some((_, name)) => write!(text, "[{name}]"),
        None => write!(text, "[U+{:04X}]", u32::from(c)),
    }
    .expect("writing to a String cannot fail");
    text.len() - start
}

#[cfg(test)]
#[path = "access_escape_tests.rs"]
mod tests;

/// Each painted scalar covers one whole escaped token or one literal scalar.
pub(crate) fn escaped_widths<'a>(raw: &'a str, shown: &'a str) -> impl Iterator<Item = usize> + 'a {
    let mut piece = String::new();
    raw.chars().zip(shown.chars()).map(move |(c, s)| {
        piece.clear();
        push_piece(&mut piece, c, s)
    })
}

/// A spacing mark may have its own advance even though it belongs to the
/// preceding base. Keep the display filter's own restrictions as well.
pub(crate) fn continues_label(c: char) -> bool {
    !c.is_ascii() && !c.is_whitespace() && (marks::contains(c) || needs_base(c))
}

/// A sanitized character that changes when shown alone needs its preceding base.
pub(crate) fn needs_base(c: char) -> bool {
    let mut bytes = [0; 4];
    let single: &str = c.encode_utf8(&mut bytes);
    !c.is_ascii() && display_safe(single, 1) != single
}

/// If the cut lands inside a run of marks, omit the base and the whole run.
/// The display filter passes some marks through without limiting their count.
pub(crate) fn complete_prefix(safe: &str, max: usize) -> &str {
    let Some((end, next)) = safe.char_indices().nth(max) else {
        return safe;
    };
    let prefix = &safe[..end];
    if !continues_label(next) {
        return prefix;
    }
    prefix
        .char_indices()
        .rev()
        .find(|&(_, c)| !continues_label(c))
        .map_or("", |(base, _)| &prefix[..base])
}
