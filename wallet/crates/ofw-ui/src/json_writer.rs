//! This module provides a small canonical JSON writer used by [`crate::A11ySnapshot::to_json`].

use std::fmt::Write;

use crate::access_id::NodeId;

const INDENT_STEP: usize = 2;
const LINE_SEPARATOR: char = '\u{2028}';
const PARAGRAPH_SEPARATOR: char = '\u{2029}';
const EXACT_FLOAT_LIMIT: f64 = 1e15;

pub(crate) struct JsonWriter {
    pub(crate) out: String,
    depth: usize,
    first_field: Vec<bool>,
}

impl JsonWriter {
    pub(crate) fn new() -> JsonWriter {
        JsonWriter {
            out: String::new(),
            depth: 0,
            first_field: Vec::new(),
        }
    }

    pub(crate) fn object(&mut self, body: impl FnOnce(&mut JsonWriter)) {
        self.out.push('{');
        self.depth += 1;
        self.first_field.push(true);
        body(self);
        let empty = self.first_field.pop().unwrap_or(true);
        self.depth -= 1;
        if !empty {
            self.newline_indent();
        }
        self.out.push('}');
    }

    pub(crate) fn field(&mut self, key: &str, value: impl FnOnce(&mut JsonWriter)) {
        if let Some(first) = self.first_field.last_mut() {
            if !*first {
                self.out.push(',');
            }
            *first = false;
        }
        self.newline_indent();
        self.str(key);
        self.out.push_str(": ");
        value(self);
    }

    pub(crate) fn array<T>(&mut self, items: &[T], mut item_fn: impl FnMut(&mut JsonWriter, &T)) {
        if items.is_empty() {
            self.out.push_str("[]");
            return;
        }
        self.out.push('[');
        self.depth += 1;
        for (idx, item) in items.iter().enumerate() {
            if idx > 0 {
                self.out.push(',');
            }
            self.newline_indent();
            item_fn(self, item);
        }
        self.depth -= 1;
        self.newline_indent();
        self.out.push(']');
    }

    pub(crate) fn id_list(&mut self, ids: &[NodeId]) {
        self.out.push('[');
        for (idx, id) in ids.iter().enumerate() {
            if idx > 0 {
                self.out.push_str(", ");
            }
            self.u64(id.raw());
        }
        self.out.push(']');
    }

    pub(crate) fn str_list(&mut self, items: &[&str]) {
        self.out.push('[');
        for (idx, item) in items.iter().enumerate() {
            if idx > 0 {
                self.out.push_str(", ");
            }
            self.str(item);
        }
        self.out.push(']');
    }

    pub(crate) fn pair(&mut self, pair: (usize, usize)) {
        let _ = write!(self.out, "[{}, {}]", pair.0, pair.1);
    }

    pub(crate) fn opt_id(&mut self, id: Option<NodeId>) {
        match id {
            Some(id) => self.u64(id.raw()),
            None => self.null(),
        }
    }

    pub(crate) fn null(&mut self) {
        self.out.push_str("null");
    }

    pub(crate) fn bool(&mut self, value: bool) {
        self.out.push_str(if value { "true" } else { "false" });
    }

    pub(crate) fn u64(&mut self, value: u64) {
        let _ = write!(self.out, "{value}");
    }

    pub(crate) fn i64(&mut self, value: i64) {
        let _ = write!(self.out, "{value}");
    }

    pub(crate) fn usize(&mut self, value: usize) {
        let _ = write!(self.out, "{value}");
    }

    pub(crate) fn f64(&mut self, value: f64) {
        if !value.is_finite() {
            return self.null();
        }
        let clean = if value == 0.0 { 0.0 } else { value };
        if clean.fract() == 0.0 && clean.abs() < EXACT_FLOAT_LIMIT {
            let _ = write!(self.out, "{clean:.0}");
        } else {
            let _ = write!(self.out, "{clean}");
        }
    }

    pub(crate) fn str(&mut self, text: &str) {
        self.out.push('"');
        for ch in text.chars() {
            match ch {
                '"' => self.out.push_str("\\\""),
                '\\' => self.out.push_str("\\\\"),
                LINE_SEPARATOR | PARAGRAPH_SEPARATOR => {
                    let _ = write!(self.out, "\\u{:04x}", u32::from(ch));
                }
                _ if ch.is_control() => {
                    let _ = write!(self.out, "\\u{:04x}", u32::from(ch));
                }
                _ => self.out.push(ch),
            }
        }
        self.out.push('"');
    }

    fn newline_indent(&mut self) {
        self.out.push('\n');
        for _ in 0..(self.depth * INDENT_STEP) {
            self.out.push(' ');
        }
    }
}
