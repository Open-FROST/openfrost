//! This module escapes untrusted labels for accessible names. Paint shows each character it can't
//! show faithfully as `◊`, so a right-to-left override and a zero-width space look the same.
//! Speech gets a token per character instead, such as `[U+202E RLO]`, so a listener can tell them
//! apart. `doc/design/wallet-accessibility.md` sets the tokens and the truncation notice.

mod marks;
mod speech;
mod text;
pub use speech::spoken_text;
pub use text::A11yText;
use text::Escape;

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

/// `presentation_label` prepares matching paint and speech for a native control.
pub fn presentation_label(raw: &str) -> (String, A11yText) {
    (
        paint_label(raw, MAX_NAME_CHARS),
        a11y_name("", raw, MAX_NAME_CHARS),
    )
}

/// Give a blank label the same fallback as paint.
pub(crate) fn a11y_label(raw: &str, fallback: impl Into<A11yText>) -> A11yText {
    let text = a11y_name("", raw, MAX_NAME_CHARS);
    if text.trim().is_empty() {
        fallback.into()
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

/// `a11y_name` joins the trusted `prefix` and the untrusted `label` into an accessible name of at
/// most `max_chars` Unicode scalars. Each character that paint shows as `◊` becomes a token such as
/// `[U+202E RLO]` or `[LF]`, and so does a literal `[`. The cap applies after escaping. A name too
/// long for it keeps whole characters and tokens and ends with [`TRUNCATED`], so no token loses
/// its closing bracket. A prefix that leaves no room for the notice is cut as well, and a cap
/// shorter than the notice cuts without one. The prefix holds no `[`, because the label could
/// close it into a token the name never held.
pub(crate) fn a11y_name(prefix: &str, label: &str, max_chars: usize) -> A11yText {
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
pub(crate) fn a11y_cell(raw: &str, bytes: usize, chars: usize) -> A11yText {
    const ELLIPSIS: &str = "…";
    let notice = if chars > 0 && ELLIPSIS.len() <= bytes {
        ELLIPSIS
    } else {
        ""
    };
    bounded("", label_source(raw), bytes, chars, notice)
}

/// Keep room for the notice at a whole token and accent boundary.
/// Look past the next mark so the sanitizer cannot replace the mark with an ellipsis.
fn bounded(prefix: &str, raw: &str, bytes: usize, chars: usize, notice: &str) -> A11yText {
    const LOOKAHEAD: usize = 2;
    let shown = display_safe(raw, bytes.min(chars).saturating_add(LOOKAHEAD));
    let prefix = prefix.chars().map(|c| (c, c));
    let room = chars - notice.chars().count();
    let (mut text, mut escapes) = (String::new(), Vec::new());
    let (mut cut, mut count) = (0, 0);
    let mut pieces = prefix.chain(raw.chars().zip(shown.chars())).peekable();
    while let Some((c, s)) = pieces.next() {
        if count == chars || text.len() == bytes {
            return text::cut(text, escapes, cut, notice);
        }
        let start = text.len();
        let width = push_piece(&mut text, c, s);
        if width > 1 {
            escapes.push(Escape::new(start, text.len(), Some(c)));
        }
        count += width;
        let fits = count <= room && text.len() <= bytes - notice.len();
        let whole = pieces
            .peek()
            .is_none_or(|&(_, next)| !continues_label(next));
        if fits && whole {
            cut = text.len();
        } else if count > chars || text.len() > bytes {
            return text::cut(text, escapes, cut, notice);
        }
    }
    A11yText::new(text, escapes)
}

/// Write tokens directly into the result. All generated token text is ASCII.
fn push_piece(text: &mut String, c: char, shown: char) -> usize {
    use std::fmt::Write;
    if (shown != LOZENGE || c == LOZENGE) && c != TOKEN_OPEN {
        text.push(c);
        return 1;
    }
    let start = text.len();
    match speech::named(c) {
        Some(name) => write!(text, "[{name}]"),
        None => write!(text, "[U+{:04X}]", u32::from(c)),
    }
    .expect("writing to a String cannot fail");
    text.len() - start
}

/// A page groups a base or generated token with any marks that follow it.
#[derive(Clone, Default)]
pub(crate) struct LabelPiece {
    pub text: String,
    token: Option<(char, usize)>,
}

impl LabelPiece {
    pub fn clear(&mut self) {
        self.text.clear();
        self.token = None;
    }

    pub fn push(&mut self, c: char, shown: char) {
        let width = push_piece(&mut self.text, c, shown);
        if width > 1 {
            self.token = Some((c, width));
        }
    }

    pub fn escaped_mark(c: char) -> Self {
        let text = format!("[U+{:04X}]", u32::from(c));
        Self {
            token: Some((c, text.len())),
            text,
        }
    }

    pub fn page(pieces: &[Self]) -> A11yText {
        let mut text = String::new();
        let mut escapes = Vec::new();
        for piece in pieces {
            if let Some((c, len)) = piece.token {
                escapes.push(Escape::new(text.len(), text.len() + len, Some(c)));
            }
            text.push_str(&piece.text);
        }
        A11yText::new(text, escapes)
    }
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
