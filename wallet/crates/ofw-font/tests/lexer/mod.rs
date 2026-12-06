//! This module reads Rust source the way the compiler splits it into tokens, closely enough for the
//! name scans in `tests/names.rs`. It strips comments, lifetimes and literals, so only identifiers
//! in code count.

/// `names` says whether `code` holds `name` as a whole identifier outside comments and literals.
pub fn names(code: &str, name: &str) -> bool {
    let stripped = strip_comments_and_literals(code);
    stripped
        .split(|c: char| !is_ident_char(c))
        .any(|word| word == name)
}

/// Rust treats left-to-right and right-to-left marks as whitespace, though `char::is_whitespace`
/// excludes both marks.
const LEFT_TO_RIGHT_MARK: char = '\u{200E}';
const RIGHT_TO_LEFT_MARK: char = '\u{200F}';

fn is_whitespace(c: char) -> bool {
    c.is_whitespace() || c == LEFT_TO_RIGHT_MARK || c == RIGHT_TO_LEFT_MARK
}

fn is_ident_start(c: char) -> bool {
    !is_whitespace(c) && (c.is_ascii_alphabetic() || c == '_' || !c.is_ascii())
}

fn is_ident_char(c: char) -> bool {
    !is_whitespace(c) && (c.is_ascii_alphanumeric() || c == '_' || !c.is_ascii())
}

fn ident_end(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() && is_ident_char(chars[i]) {
        i += 1;
    }
    i
}

/// `strip_comments_and_literals` replaces comments, lifetimes and literals with spaces so
/// identifier tokens on either side never merge.
fn strip_comments_and_literals(code: &str) -> String {
    let normalized = code.replace("\r\n", "\n");
    let chars: Vec<char> = normalized.chars().collect();
    let mut out = String::with_capacity(normalized.len());
    let mut i = 0;
    while i < chars.len() {
        if let Some(next) = skip_comment(&chars, i) {
            out.push(' ');
            i = next;
        } else if let Some(next) = skip_quote_token(&chars, i) {
            out.push(' ');
            i = next;
        } else if let Some(next) = take_word_or_prefixed_literal(&chars, i, &mut out) {
            i = next;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn skip_comment(chars: &[char], i: usize) -> Option<usize> {
    if chars[i] == '/' && chars.get(i + 1) == Some(&'/') {
        let mut j = i + 2;
        while j < chars.len() && chars[j] != '\n' {
            j += 1;
        }
        return Some(j);
    }
    if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
        return Some(skip_block_comment(chars, i));
    }
    None
}

fn skip_block_comment(chars: &[char], mut i: usize) -> usize {
    let mut depth = 0usize;
    while i < chars.len() {
        if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
            depth += 1;
            i += 2;
        } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return i;
            }
        } else {
            i += 1;
        }
    }
    i
}

fn skip_quote_token(chars: &[char], i: usize) -> Option<usize> {
    if chars[i] == '"' {
        return Some(skip_quoted(chars, i + 1, '"'));
    }
    if chars[i] != '\'' {
        return None;
    }
    skip_char_literal(chars, i).or_else(|| skip_lifetime(chars, i))
}

/// The `r#` prefix on a raw identifier takes two characters.
const RAW_IDENT_PREFIX: usize = 2;

fn raw_ident_end(chars: &[char], i: usize) -> Option<usize> {
    if chars.get(i) == Some(&'r')
        && chars.get(i + 1) == Some(&'#')
        && chars
            .get(i + RAW_IDENT_PREFIX)
            .is_some_and(|&c| is_ident_start(c))
    {
        Some(ident_end(chars, i + RAW_IDENT_PREFIX))
    } else {
        None
    }
}

fn skip_lifetime(chars: &[char], i: usize) -> Option<usize> {
    if let Some(end) = raw_ident_end(chars, i + 1) {
        return Some(end);
    }
    if chars.get(i + 1).is_some_and(|&c| is_ident_start(c)) {
        return Some(ident_end(chars, i + 1));
    }
    None
}

fn take_word_or_prefixed_literal(chars: &[char], i: usize, out: &mut String) -> Option<usize> {
    if let Some(end) = raw_ident_end(chars, i) {
        out.push(' ');
        out.extend(&chars[i + RAW_IDENT_PREFIX..end]);
        out.push(' ');
        return Some(end);
    }
    if !is_ident_char(chars[i]) {
        return None;
    }
    let end = ident_end(chars, i);
    if let Some(next) = skip_prefixed_literal(chars, i, end) {
        out.push(' ');
        return Some(next);
    }
    out.extend(&chars[i..end]);
    Some(end)
}

fn skip_prefixed_literal(chars: &[char], start: usize, end: usize) -> Option<usize> {
    match &chars[start..end] {
        ['r'] | ['b', 'r'] | ['c', 'r'] => skip_raw_string_body(chars, end),
        ['b'] if chars.get(end) == Some(&'"') => Some(skip_quoted(chars, end + 1, '"')),
        ['b'] if chars.get(end) == Some(&'\'') => skip_char_literal(chars, end),
        ['c'] if chars.get(end) == Some(&'"') => Some(skip_quoted(chars, end + 1, '"')),
        _ => None,
    }
}

fn skip_suffix(chars: &[char], i: usize) -> usize {
    if chars.get(i).is_some_and(|&c| is_ident_start(c)) {
        ident_end(chars, i + 1)
    } else {
        i
    }
}

fn skip_quoted(chars: &[char], mut i: usize, quote: char) -> usize {
    while i < chars.len() {
        if chars[i] == '\\' {
            i = (i + 2).min(chars.len());
        } else if chars[i] == quote {
            return skip_suffix(chars, i + 1);
        } else {
            i += 1;
        }
    }
    i
}

fn skip_raw_string_body(chars: &[char], mut j: usize) -> Option<usize> {
    let mut hashes = 0usize;
    while chars.get(j) == Some(&'#') {
        hashes += 1;
        j += 1;
    }
    if chars.get(j) != Some(&'"') {
        return None;
    }
    j += 1;
    while j < chars.len() {
        if chars[j] == '"'
            && chars.len() - (j + 1) >= hashes
            && chars[j + 1..j + 1 + hashes].iter().all(|&c| c == '#')
        {
            return Some(skip_suffix(chars, j + 1 + hashes));
        }
        j += 1;
    }
    Some(chars.len())
}

fn skip_char_literal(chars: &[char], i: usize) -> Option<usize> {
    if chars[i] != '\'' {
        return None;
    }
    match chars.get(i + 1) {
        Some('\\') => Some(skip_quoted(chars, i + 1, '\'')),
        Some(&c) if c != '\'' && c != '\n' && chars.get(i + 2) == Some(&'\'') => {
            Some(skip_suffix(chars, i + 3))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
