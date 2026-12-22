//! Decoded items, with typed accessors.

/// One decoded item. Strings borrow from the input, which holds only public data and ciphertext.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Value<'a> {
    /// An unsigned integer (major type 0).
    Unsigned(u64),
    /// A negative integer -1 - n (major type 1), holding n.
    Negative(u64),
    /// A byte string (major type 2).
    Bytes(&'a [u8]),
    /// A text string (major type 3).
    Text(&'a str),
    /// An array (major type 4).
    Array(Vec<Value<'a>>),
    /// A map (major type 5), with its entries in canonical key order.
    Map(Vec<(Value<'a>, Value<'a>)>),
    /// False or true.
    Bool(bool),
    /// The simple value null.
    Null,
    /// The simple value undefined.
    Undefined,
}

/// A view of one decoded map's entries.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Map<'v, 'a>(&'v [(Value<'a>, Value<'a>)]);

impl<'v, 'a> Map<'v, 'a> {
    /// Returns the value under the integer key `key`.
    pub(crate) fn int(&self, key: i64) -> Option<&'v Value<'a>> {
        self.0
            .iter()
            .find(|(k, _)| k.as_int() == Some(key))
            .map(|(_, v)| v)
    }

    /// Returns the value under the text key `key`.
    pub(crate) fn text(&self, key: &str) -> Option<&'v Value<'a>> {
        self.0
            .iter()
            .find(|(k, _)| k.as_text() == Some(key))
            .map(|(_, v)| v)
    }

    /// Returns the map's entries in canonical order.
    pub(crate) fn entries(&self) -> &'v [(Value<'a>, Value<'a>)] {
        self.0
    }

    /// Returns the number of entries.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }
}

impl<'a> Value<'a> {
    pub(crate) fn as_map(&self) -> Option<Map<'_, 'a>> {
        match self {
            Value::Map(entries) => Some(Map(entries)),
            _ => None,
        }
    }

    pub(crate) fn as_array(&self) -> Option<&[Value<'a>]> {
        match self {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    pub(crate) fn as_bytes(&self) -> Option<&'a [u8]> {
        match self {
            Value::Bytes(bytes) => Some(bytes),
            _ => None,
        }
    }

    pub(crate) fn as_text(&self) -> Option<&'a str> {
        match self {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }

    pub(crate) fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub(crate) fn as_uint(&self) -> Option<u64> {
        match self {
            Value::Unsigned(value) => Some(*value),
            _ => None,
        }
    }

    /// Returns the integer as an `i64`, or `None` for a value outside that range or another type.
    pub(crate) fn as_int(&self) -> Option<i64> {
        match self {
            Value::Unsigned(value) => i64::try_from(*value).ok(),
            // -1 - n equals !n in two's complement, for every n up to i64::MAX.
            Value::Negative(n) => i64::try_from(*n).ok().map(|n| !n),
            _ => None,
        }
    }
}
