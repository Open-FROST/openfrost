//! This module holds a parsed JSON value and its numbers.

/// This is one JSON value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// This is `null`.
    Null,
    /// This is `true` or `false`.
    Bool(bool),
    /// This is a number, kept as its text.
    Number(Number),
    /// This is a string, with its escapes decoded.
    String(String),
    /// This is an array.
    Array(Vec<Value>),
    /// This is an object, with its members in the input's order. A parsed object never repeats
    /// a key. Two objects are equal only when their members match in the same order.
    Object(Vec<(String, Value)>),
}

impl Value {
    /// `get` gives the value of an object's member with the key, or `None` when the value isn't
    /// an object or has no such member. When a built object repeats a key, the first member wins.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Self::Object(members) => members
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }
}

/// This is a JSON number, kept as the text the input gave, such as `-0` or `2.5e3`.
///
/// The text keeps every digit, so a caller can read an amount such as `0.00012345` exactly from
/// [`Number::as_str`] and never through a float. Two numbers are equal when their texts are
/// equal, so `1.0` and `1` differ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Number {
    /// This always matches JSON's number grammar, because only the parser and the `From`
    /// conversions build a number.
    text: String,
}

impl Number {
    /// This wraps text the parser has already checked against JSON's number grammar.
    pub(crate) fn from_text(text: String) -> Self {
        Self { text }
    }

    /// `as_str` gives the number's text, exactly as the input wrote the number.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// `as_u64` gives the number when its text is an integer with no sign, fraction or exponent
    /// that fits a `u64`. So `-0` gives `None`, like `1.0` and `1e3`.
    pub fn as_u64(&self) -> Option<u64> {
        self.text.parse().ok()
    }

    /// `as_i64` gives the number when its text is an integer with no fraction or exponent that
    /// fits an `i64`.
    pub fn as_i64(&self) -> Option<i64> {
        self.text.parse().ok()
    }

    /// `as_f64` gives the nearest `f64`, or `None` when the number is too large for an `f64`.
    pub fn as_f64(&self) -> Option<f64> {
        self.text
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
    }
}

impl From<u64> for Number {
    fn from(number: u64) -> Self {
        Self::from_text(number.to_string())
    }
}

impl From<i64> for Number {
    fn from(number: i64) -> Self {
        Self::from_text(number.to_string())
    }
}
