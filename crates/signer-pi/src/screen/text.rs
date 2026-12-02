//! This module prepares text for the screen. It makes app text inert, wraps lines to fit, and
//! groups long codes.

/// This is what stands in for a character the screen won't show unchanged.
pub const NOT_SHOWN: char = '?';

/// `inert` makes text from the app safe to show, by keeping only characters the font draws as
/// themselves. Controls could start lines, and invisible and bidirectional marks could hide or
/// reorder text. They become [`NOT_SHOWN`], as does every character the font lacks, so nothing is
/// hidden.
pub fn inert(text: &str) -> String {
    text.chars()
        .map(|c| if drawable(c) { c } else { NOT_SHOWN })
        .collect()
}

/// `drawable` says whether `c` is printable ASCII or printable Latin-1, which the screen's ISO
/// 8859-1 fonts draw. The no-break space and the soft hyphen are left out, because they look like
/// nothing.
fn drawable(c: char) -> bool {
    matches!(c, ' '..='~' | '¡'..='¬' | '®'..='ÿ')
}

/// `wrap_exact` cuts `text` into lines of `columns` characters, and keeps every character.
pub fn wrap_exact(text: &str, columns: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return vec![String::new()];
    }
    chars
        .chunks(columns)
        .map(|line| line.iter().collect())
        .collect()
}

/// `wrap_words` wraps prose at spaces into lines of at most `columns` characters. A word too long
/// for a line is cut.
pub fn wrap_words(text: &str, columns: usize) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    let mut line = String::new();
    for word in text.split_whitespace() {
        let fits = line.chars().count() + 1 + word.chars().count() <= columns;
        if !line.is_empty() && !fits {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
        while line.chars().count() > columns {
            let rest = line.split_off(line.char_indices().nth(columns).map_or(0, |(i, _)| i));
            lines.push(std::mem::replace(&mut line, rest));
        }
    }
    lines.push(line);
    lines
}

/// `group` spaces `text` into groups of `size` characters, as Frostsnap devices show addresses,
/// which makes them easier to compare.
pub fn group(text: &str, size: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    let groups: Vec<String> = chars.chunks(size).map(|g| g.iter().collect()).collect();
    groups.join(" ")
}

/// `btc` writes an amount in bitcoin with all eight decimals, from whole satoshis, so it is never
/// rounded.
pub fn btc(amount: bitcoin::Amount) -> String {
    const SATS_PER_BTC: u64 = 100_000_000;
    let sats = amount.to_sat();
    format!("{}.{:08} BTC", sats / SATS_PER_BTC, sats % SATS_PER_BTC)
}
