//! Only the sanitizer records the source and byte range of each generated token.
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Escape {
    pub start: usize,
    pub end: usize,
    pub scalar: Option<char>,
}

impl Escape {
    pub(super) fn new(start: usize, end: usize, scalar: Option<char>) -> Self {
        Self { start, end, scalar }
    }
}

/// `A11yText` keeps accessible text and its speech substitutions together.
/// Converting a string preserves literal brackets. Only the sanitizer can
/// identify a bracketed token as a replacement for another character.
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct A11yText(Arc<Content>);

// Snapshots and the table cache share immutable strings and their substitutions.
#[derive(Default, PartialEq, Eq, Hash)]
struct Content {
    text: String,
    escapes: Vec<Escape>,
}

// SetText can carry a rejected edit. Only the last owner can wipe its buffer.
impl Drop for Content {
    fn drop(&mut self) {
        crate::wipe_string(&mut self.text);
    }
}

impl A11yText {
    pub(super) fn new(mut text: String, mut escapes: Vec<Escape>) -> Self {
        text.shrink_to_fit();
        escapes.shrink_to_fit();
        Self(Arc::new(Content { text, escapes }))
    }

    pub(super) fn escapes(&self) -> &[Escape] {
        &self.0.escapes
    }

    /// `join` preserves the origin of each part of a spoken message.
    pub fn join(parts: impl IntoIterator<Item = Self>, separator: &str) -> Self {
        let mut text = String::new();
        let mut escapes = Vec::new();
        let sep = Self::from(separator);
        for (i, part) in parts.into_iter().enumerate() {
            if i > 0 {
                sep.append_to(&mut text, &mut escapes);
            }
            part.append_to(&mut text, &mut escapes);
        }
        Self::new(text, escapes)
    }

    pub(crate) fn surround(self, prefix: &str, suffix: &str) -> Self {
        Self::join([prefix.into(), self, suffix.into()], "")
    }

    fn append_to(&self, text: &mut String, escapes: &mut Vec<Escape>) {
        let offset = text.len();
        escapes.extend(
            self.escapes()
                .iter()
                .map(|s| Escape::new(offset + s.start, offset + s.end, s.scalar)),
        );
        text.push_str(self);
    }

    /// `as_str` borrows the text used by the snapshot schema.
    pub fn as_str(&self) -> &str {
        &self.0.text
    }

    /// `into_string` takes the text without any speech substitutions.
    pub fn into_string(self) -> String {
        match Arc::try_unwrap(self.0) {
            Ok(mut inner) => std::mem::take(&mut inner.text),
            Err(shared) => shared.text.clone(),
        }
    }

    #[cfg(test)]
    pub(crate) fn capacity(&self) -> usize {
        self.0.text.capacity()
    }
}

pub(super) fn cut(
    mut text: String,
    mut escapes: Vec<Escape>,
    cut: usize,
    notice: &str,
) -> A11yText {
    text.truncate(cut);
    escapes.retain(|span| span.end <= cut);
    text.push_str(notice);
    if notice == super::TRUNCATED {
        escapes.push(Escape::new(
            cut + notice.len() - notice.trim_start().len(),
            text.len(),
            None,
        ));
    }
    A11yText::new(text, escapes)
}

impl From<String> for A11yText {
    fn from(text: String) -> Self {
        // A custom widget can supply raw controls directly. Record those scalars
        // without interpreting any of the surrounding text as token syntax.
        let mut escapes = Vec::new();
        if !text.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
            for ((start, c), s) in text.char_indices().zip(ofw_font::display_safe_chars(&text)) {
                if c != s {
                    escapes.push(Escape::new(start, start + c.len_utf8(), Some(c)));
                }
            }
        }
        // Shrinking an incoming edit can release its original buffer before the wipe.
        Self(Arc::new(Content { text, escapes }))
    }
}

impl From<&str> for A11yText {
    fn from(s: &str) -> Self {
        s.to_string().into()
    }
}

impl From<&String> for A11yText {
    fn from(s: &String) -> Self {
        s.as_str().into()
    }
}

impl From<&A11yText> for A11yText {
    fn from(s: &A11yText) -> Self {
        s.clone()
    }
}

impl std::ops::Deref for A11yText {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0.text
    }
}

impl std::fmt::Display for A11yText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.text.fmt(f)
    }
}

impl std::fmt::Debug for A11yText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.text.fmt(f)
    }
}

impl PartialEq<str> for A11yText {
    fn eq(&self, other: &str) -> bool {
        self.0.text == other
    }
}

impl PartialEq<&str> for A11yText {
    fn eq(&self, other: &&str) -> bool {
        self.0.text == *other
    }
}

impl PartialEq<String> for A11yText {
    fn eq(&self, other: &String) -> bool {
        self.0.text == *other
    }
}
