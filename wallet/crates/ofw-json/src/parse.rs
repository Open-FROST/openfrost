//! This module puts JSON's tokens together into values, with an explicit stack of open arrays
//! and objects. Nesting costs heap memory, bounded by the depth limit, and never a recursive
//! call.

use std::collections::btree_map::{BTreeMap, Entry};

use crate::cursor::Cursor;
use crate::value::Value;
use crate::{ErrorKind, JsonError, Limits, MAX_DEPTH_CEILING};

/// `parse` reads one JSON value from the input, which must hold that value and nothing else but
/// whitespace.
///
/// The input must be UTF-8 with no byte order mark. The length is checked against
/// [`Limits::max_bytes`] before anything else. Each value is counted against
/// [`Limits::max_values`] before the parser reads it. Nesting is checked against
/// [`Limits::max_depth`], capped at 256, as each array or object opens. The error says what went
/// wrong and at which byte.
pub fn parse(input: &[u8], limits: Limits) -> Result<Value, JsonError> {
    read(input, limits, None)
}

/// Parse like [`parse`], streaming a named top-level string member to `emit`.
/// The object contains an empty string in its place. Other types, nested
/// members and missing fields behave as usual. The callback receives UTF-8
/// fragments in order, with escapes decoded. It may run before a later error.
/// Discard all fragments on failure. Their total length is bounded by the input.
pub fn parse_extract(
    input: &[u8],
    limits: Limits,
    key: &str,
    emit: &mut dyn FnMut(&str),
) -> Result<Value, JsonError> {
    read(input, limits, Some(Extract { key, emit }))
}

struct Extract<'a> {
    key: &'a str,
    emit: &'a mut dyn FnMut(&str),
}

fn read(input: &[u8], limits: Limits, extract: Option<Extract<'_>>) -> Result<Value, JsonError> {
    if input.len() > limits.max_bytes {
        return Err(JsonError {
            offset: limits.max_bytes,
            kind: ErrorKind::TooLarge,
        });
    }
    let text = std::str::from_utf8(input).map_err(|error| JsonError {
        offset: error.valid_up_to(),
        kind: ErrorKind::InvalidUtf8,
    })?;
    let mut parser = Parser {
        cursor: Cursor::new(text),
        extract,
        selected: false,
        max_depth: limits.max_depth.min(MAX_DEPTH_CEILING),
        values_left: limits.max_values,
        stack: Vec::new(),
    };
    let value = parser.value()?;
    parser.cursor.skip_whitespace();
    if !parser.cursor.at_end() {
        return Err(parser.cursor.error(ErrorKind::TrailingData));
    }
    Ok(value)
}

/// This walks the input once, from left to right.
struct Parser<'a, 'b> {
    extract: Option<Extract<'b>>,
    selected: bool,
    cursor: Cursor<'a>,
    max_depth: usize,
    /// This is how many more values the value limit allows.
    values_left: usize,
    /// These are the arrays and objects that are open, innermost last.
    stack: Vec<Frame>,
}

/// This is an array or object that is open, with the members it has so far.
enum Frame {
    Array(Vec<Value>),
    Object(Members),
}

/// This is an open object's members. Each key waits in `keys` until the object closes, so a
/// repeated key is caught as it arrives, and the parser keeps one copy of each key.
struct Members {
    /// These are the members so far, each with an empty key until the object closes.
    entries: Vec<(String, Value)>,
    /// These are the keys so far, each with the index of its member in `entries`.
    keys: BTreeMap<String, usize>,
}

/// This is what follows a complete value.
enum Next {
    /// The value is the whole input's value.
    Done(Value),
    /// The value closed its array or object, which is complete in turn.
    Closed(Value),
    /// A comma followed the value, so the parser reads another member.
    Member,
}

impl Frame {
    fn push(&mut self, value: Value) {
        match self {
            Self::Array(items) => items.push(value),
            Self::Object(members) => members.entries.push((String::new(), value)),
        }
    }

    fn closer(&self) -> u8 {
        match self {
            Self::Array(_) => b']',
            Self::Object(_) => b'}',
        }
    }

    /// This closes the container. A `Vec`'s first allocation holds four members, so an input of
    /// many one-member arrays would take far more memory than its length suggests. A closed
    /// container gives back the room it didn't fill. An object's keys move into their members.
    fn into_value(self) -> Value {
        match self {
            Self::Array(mut items) => {
                items.shrink_to_fit();
                Value::Array(items)
            }
            Self::Object(mut members) => {
                for (key, index) in members.keys {
                    if let Some(entry) = members.entries.get_mut(index) {
                        entry.0 = key;
                    }
                }
                members.entries.shrink_to_fit();
                Value::Object(members.entries)
            }
        }
    }
}

impl Parser<'_, '_> {
    /// This reads a whole value. Each pass of the outer loop starts one value, and the inner loop
    /// hands each complete value to its container until a container needs another member.
    fn value(&mut self) -> Result<Value, JsonError> {
        loop {
            let Some(mut value) = self.start_value()? else {
                continue;
            };
            loop {
                match self.finish_value(value)? {
                    Next::Done(whole) => return Ok(whole),
                    Next::Closed(container) => value = container,
                    Next::Member => break,
                }
            }
        }
    }

    /// This reads a scalar or an empty container whole. For a container with members, it opens
    /// the container and gives `None`, so the next pass reads the first member.
    fn start_value(&mut self) -> Result<Option<Value>, JsonError> {
        self.cursor.skip_whitespace();
        self.count_value()?;
        if std::mem::take(&mut self.selected) && self.cursor.peek() == Some(b'"') {
            if let Some(extract) = &mut self.extract {
                self.cursor.bump();
                self.cursor.string_body(extract.emit)?;
                return Ok(Some(Value::String(String::new())));
            }
        }
        match self.cursor.peek() {
            Some(b'[') => self.open_array(),
            Some(b'{') => self.open_object(),
            _ => self.cursor.scalar().map(Some),
        }
    }

    /// This counts the value that starts at the cursor, and refuses it when the value limit
    /// allows no more, before the parser allocates anything for it.
    fn count_value(&mut self) -> Result<(), JsonError> {
        if self.values_left == 0 {
            return Err(self.cursor.error(ErrorKind::TooLarge));
        }
        self.values_left -= 1;
        Ok(())
    }

    /// This gives a complete value to the innermost open container, then reads the comma or
    /// closer after the value.
    fn finish_value(&mut self, value: Value) -> Result<Next, JsonError> {
        let Some(mut frame) = self.stack.pop() else {
            return Ok(Next::Done(value));
        };
        frame.push(value);
        self.cursor.skip_whitespace();
        if self.cursor.eat(b',') {
            if let Frame::Object(members) = &mut frame {
                self.key(members)?;
            }
            self.stack.push(frame);
            return Ok(Next::Member);
        }
        if !self.cursor.eat(frame.closer()) {
            return Err(self.cursor.error(ErrorKind::Syntax));
        }
        Ok(Next::Closed(frame.into_value()))
    }

    fn open_array(&mut self) -> Result<Option<Value>, JsonError> {
        self.enter()?;
        if self.cursor.eat(b']') {
            return Ok(Some(Value::Array(Vec::new())));
        }
        self.stack.push(Frame::Array(Vec::new()));
        Ok(None)
    }

    fn open_object(&mut self) -> Result<Option<Value>, JsonError> {
        self.enter()?;
        if self.cursor.eat(b'}') {
            return Ok(Some(Value::Object(Vec::new())));
        }
        let mut members = Members {
            entries: Vec::new(),
            keys: BTreeMap::new(),
        };
        self.key(&mut members)?;
        self.stack.push(Frame::Object(members));
        Ok(None)
    }

    /// This steps past an opening bracket or brace, when the depth limit allows one more level,
    /// and past any whitespace after the bracket or brace.
    fn enter(&mut self) -> Result<(), JsonError> {
        if self.stack.len() >= self.max_depth {
            return Err(self.cursor.error(ErrorKind::TooDeep));
        }
        self.cursor.bump();
        self.cursor.skip_whitespace();
        Ok(())
    }

    /// This reads an object's key and the colon after the key, and refuses a repeated key.
    fn key(&mut self, members: &mut Members) -> Result<(), JsonError> {
        self.cursor.skip_whitespace();
        if self.cursor.peek() != Some(b'"') {
            return Err(self.cursor.error(ErrorKind::Syntax));
        }
        let repeated = self.cursor.error(ErrorKind::DuplicateKey);
        let key = self.cursor.string()?;
        self.selected =
            self.stack.is_empty() && self.extract.as_ref().is_some_and(|x| x.key == key);
        let Entry::Vacant(slot) = members.keys.entry(key) else {
            return Err(repeated);
        };
        slot.insert(members.entries.len());
        self.cursor.skip_whitespace();
        if !self.cursor.eat(b':') {
            return Err(self.cursor.error(ErrorKind::Syntax));
        }
        Ok(())
    }
}
