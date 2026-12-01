//! This module prepares text for the screen. It makes app text inert, wraps lines to fit, and
//! groups long codes.

/// What stands in for a character the screen won't show as it is.
pub const NOT_SHOWN: char = '?';

/// Text from the app, made safe to show: only characters the font draws as themselves stay.
/// Controls could start lines, and invisible and bidirectional marks could hide or reorder text.
/// They become [`NOT_SHOWN`], and so does anything the font lacks, so nothing is hidden.
pub fn inert(text: &str) -> String {
    text.chars()
        .map(|c| if drawable(c) { c } else { NOT_SHOWN })
        .collect()
}

/// Printable ASCII and printable Latin-1, which the screen's ISO 8859-1 fonts draw. No-break
/// space and soft hyphen are left out: they look like nothing.
fn drawable(c: char) -> bool {
    matches!(c, ' '..='~' | '¡'..='¬' | '®'..='ÿ')
}

/// Cuts `text` into lines of `columns` characters, keeping every character.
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

/// Wraps prose at spaces into lines of at most `columns` characters. A word too long for a line
/// is cut.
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

/// `size` characters at a time, spaced, as Frostsnap devices show addresses: easier to compare.
pub fn group(text: &str, size: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    let groups: Vec<String> = chars.chunks(size).map(|g| g.iter().collect()).collect();
    groups.join(" ")
}

/// An amount in bitcoin with all eight decimals, from whole satoshis: never rounded.
pub fn btc(amount: bitcoin::Amount) -> String {
    const SATS_PER_BTC: u64 = 100_000_000;
    let sats = amount.to_sat();
    format!("{}.{:08} BTC", sats / SATS_PER_BTC, sats % SATS_PER_BTC)
}
