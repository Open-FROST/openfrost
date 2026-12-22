//! This module implements [`SecureTextField`], a fixed-capacity secret text input backed by
//! [`ofw_secret::Secret`].

mod a11y;
mod buffer;
mod input;
mod paint;
mod safe_char;
#[cfg(test)]
mod tests;
mod widget;

use std::fmt;

use crate::access_escape::paint_label;

use self::buffer::SecureBuffer;
use crate::access::{A11yEvent, NodeId};
use crate::event::AppEffect;
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::theme::{TextStyle, Theme};

const DEFAULT_WIDTH: f32 = 220.0;
const FALLBACK_NAME: &str = "Password";
const MAX_META_CHARS: usize = 160;
const PAD_X: f32 = 8.0;
const PAD_Y: f32 = 6.0;

/// `SecureTextField` collects passwords or PINs inside a fixed-capacity [`ofw_secret::Secret`]
/// buffer. It hides its value from accessibility trees, blocks clipboard copy and wipes its buffer
/// on edit, clear and drop.
///
/// Cloning a secure field would copy secret bytes, so this code fails to compile.
///
/// ```compile_fail
/// use ofw_ui::SecureTextField;
/// let field = SecureTextField::new(32);
/// let _copy = field.clone();
/// ```
///
/// Formatting a secure field as display text could leak secret bytes, so this code fails to
/// compile.
///
/// ```compile_fail
/// use ofw_ui::SecureTextField;
/// let field = SecureTextField::new(32);
/// let _text = format!("{field}");
/// ```
pub struct SecureTextField {
    id: NodeId,
    name: crate::A11yText,
    live_name: crate::A11yText,
    placeholder: String,
    buf: SecureBuffer,
    allow_paste: bool,
    reveal: bool,
    preferred_width: Option<f32>,
    fill_width: bool,
    disabled: bool,
    read_only: bool,
    required: bool,
    invalid: bool,
    size: Size,
    scroll_x: f32,
    last_font_pt: f32,
    pending_effects: Vec<AppEffect>,
    pending_a11y: Vec<A11yEvent>,
}

impl SecureTextField {
    /// `new` builds an empty secure field holding at most `capacity` UTF-8 bytes without
    /// reallocating.
    pub fn new(capacity: usize) -> SecureTextField {
        SecureTextField {
            id: NodeId::next(),
            name: FALLBACK_NAME.into(),
            live_name: FALLBACK_NAME.into(),
            placeholder: String::new(),
            buf: SecureBuffer::new(capacity),
            allow_paste: false,
            reveal: false,
            preferred_width: Some(DEFAULT_WIDTH),
            fill_width: false,
            disabled: false,
            read_only: false,
            required: false,
            invalid: false,
            size: Size::ZERO,
            scroll_x: 0.0,
            last_font_pt: Theme::light().font_size(TextStyle::Body),
            pending_effects: Vec::new(),
            pending_a11y: Vec::new(),
        }
    }

    /// `with_id` assigns an explicit [`NodeId`] to this field.
    pub fn with_id(mut self, id: NodeId) -> SecureTextField {
        self.id = id;
        self
    }

    /// `with_name` sets the sanitized accessible name, using `"Password"` when blank.
    pub fn with_name(mut self, name: impl Into<String>) -> SecureTextField {
        let raw = name.into();
        self.name = crate::access_escape::a11y_label(&raw, FALLBACK_NAME);
        self.live_name = crate::sanitize_live_arg(&raw);
        if self.live_name.trim().is_empty() {
            self.live_name = FALLBACK_NAME.into();
        }
        self
    }

    /// `placeholder` sets the muted hint shown while the field is empty.
    pub fn placeholder(mut self, text: impl Into<String>) -> SecureTextField {
        self.placeholder = paint_label(&text.into(), MAX_META_CHARS);
        self
    }

    /// `allow_paste` configures whether pasted text is accepted into this field.
    pub fn allow_paste(mut self, allow: bool) -> SecureTextField {
        self.allow_paste = allow;
        self
    }

    /// `set_allow_paste` updates whether pasted text is accepted into this field.
    pub fn set_allow_paste(&mut self, allow: bool) {
        self.allow_paste = allow;
    }

    /// `reveal` configures whether characters paint individually instead of masked bullets.
    pub fn reveal(mut self, reveal: bool) -> SecureTextField {
        self.reveal = reveal;
        self
    }

    /// `set_reveal` toggles revealed single-glyph painting and resets hidden scroll metrics.
    pub fn set_reveal(&mut self, reveal: bool) {
        self.reveal = reveal;
        if !reveal {
            self.scroll_x = 0.0;
        }
        self.sync_scroll_default();
    }

    /// `is_revealed` reports whether characters paint revealed instead of bullets.
    pub fn is_revealed(&self) -> bool {
        self.reveal
    }

    /// `width` sets a fixed preferred width in logical points.
    pub fn width(mut self, width: f32) -> SecureTextField {
        self.preferred_width = Some(non_neg(width));
        self.fill_width = false;
        self
    }

    /// `fill_width` expands this field to fill the maximum width given at layout.
    pub fn fill_width(mut self) -> SecureTextField {
        self.fill_width = true;
        self
    }

    /// `disabled` configures whether this field rejects focus and interaction.
    pub fn disabled(mut self, disabled: bool) -> SecureTextField {
        self.disabled = disabled;
        self
    }

    /// `read_only` configures whether edits are rejected while caret navigation stays active.
    pub fn read_only(mut self, read_only: bool) -> SecureTextField {
        self.read_only = read_only;
        self
    }

    /// `required` marks this field as required for form submission.
    pub fn required(mut self, required: bool) -> SecureTextField {
        self.required = required;
        self
    }

    /// `invalid` marks this field as failing validation.
    pub fn invalid(mut self, invalid: bool) -> SecureTextField {
        self.invalid = invalid;
        self
    }

    /// `capacity` returns the fixed byte capacity of the secret buffer.
    pub fn capacity(&self) -> usize {
        self.buf.capacity()
    }

    /// `len` returns the number of UTF-8 bytes currently stored.
    pub fn len(&self) -> usize {
        self.buf.len()
    }

    /// `char_count` returns the number of Unicode scalar values currently stored.
    pub fn char_count(&self) -> usize {
        self.buf.char_count()
    }

    /// `is_empty` reports whether zero bytes are currently stored.
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// `with_secret` lends the stored UTF-8 bytes directly from the secret buffer without copying.
    pub fn with_secret<R>(&self, f: impl FnOnce(&[u8]) -> R) -> R {
        f(self.buf.as_bytes())
    }

    /// `clear` wipes every byte of the backing secret buffer and resets caret and selection.
    pub fn clear(&mut self) {
        let prev_caret = self.buf.caret;
        let prev_sel = self.buf.selection();
        self.buf.clear();
        self.scroll_x = 0.0;
        if prev_caret != 0 {
            self.pending_a11y.push(A11yEvent::CaretChanged {
                id: self.id,
                caret: 0,
            });
        }
        if prev_sel != (0, 0) {
            self.pending_a11y.push(A11yEvent::SelectionTextChanged {
                id: self.id,
                selection: (0, 0),
            });
        }
    }

    fn local_rect(&self) -> Rect {
        Rect::from_origin_size(Point::ZERO, self.size)
    }
}

impl fmt::Debug for SecureTextField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecureTextField(..)")
    }
}
