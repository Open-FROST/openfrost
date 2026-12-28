//! This module implements [`TextField`], a single-line editable text widget with IME composition,
//! selection, clipboard and accessibility range support.

mod a11y;
mod buffer;
mod input;
mod paint;
mod pointer;
mod screen;
mod words;

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use crate::access_escape::paint_label;

use self::buffer::TextBuffer;
pub use self::screen::{TextDecoder, TextValidator};
use crate::access::{A11yAction, A11yBuilder, A11yResult, A11yValue, NodeId};
use crate::event::{Event, Handled};
use crate::geometry::{non_neg, Size};
use crate::render::PaintCx;
use crate::theme::{TextStyle, Theme, DEFAULT_TARGET_SIZE};
use crate::widget::{EventCx, LayoutCx, Widget};

const DEFAULT_WIDTH: f32 = 220.0;
const FALLBACK_NAME: &str = "Text field";
const MAX_META_CHARS: usize = 160;
const PAD_X: f32 = 8.0;
const PAD_Y: f32 = 6.0;

type ChangeHandler = Box<dyn FnMut(&str)>;

/// `TextField` accepts single-line text input with keyboard, pointer, IME and accessibility
/// editing.
pub struct TextField {
    id: NodeId,
    name: crate::A11yText,
    placeholder: String,
    hint: crate::A11yText,
    buf: TextBuffer,
    validation: screen::Validation,
    preferred_width: Option<f32>,
    fill_width: bool,
    read_only: bool,
    disabled: bool,
    required: bool,
    invalid: bool,
    clear_invalid_on_edit: bool,
    described_by: Option<NodeId>,
    size: Size,
    scroll_x: f32,
    dragging: bool,
    last_font_pt: f32,
    edit_epoch: u64,
    committed_preedit: bool,
    on_change: Option<ChangeHandler>,
}

impl TextField {
    /// `new` builds an empty editable text field with default width and accessible name.
    pub fn new() -> TextField {
        TextField {
            id: NodeId::next(),
            name: FALLBACK_NAME.into(),
            placeholder: String::new(),
            hint: Default::default(),
            buf: TextBuffer::new(),
            validation: screen::Validation::default(),
            preferred_width: Some(DEFAULT_WIDTH),
            fill_width: false,
            read_only: false,
            disabled: false,
            required: false,
            invalid: false,
            clear_invalid_on_edit: false,
            described_by: None,
            size: Size::ZERO,
            scroll_x: 0.0,
            dragging: false,
            last_font_pt: Theme::light().font_size(TextStyle::Body),
            edit_epoch: 0,
            committed_preedit: false,
            on_change: None,
        }
    }

    /// `with_id` assigns an explicit [`NodeId`] to this field.
    pub fn with_id(mut self, id: NodeId) -> TextField {
        self.id = id;
        self
    }

    /// `with_name` sets the sanitized accessible name, using `"Text field"` when blank.
    pub fn with_name(mut self, name: impl Into<String>) -> TextField {
        self.name = crate::access_escape::a11y_label(&name.into(), FALLBACK_NAME);
        self
    }

    /// `placeholder` sets the muted hint shown when the field is empty.
    pub fn placeholder(mut self, text: impl Into<String>) -> TextField {
        let raw = text.into();
        self.placeholder = paint_label(&raw, MAX_META_CHARS);
        self.hint = crate::access_escape::a11y_name("", &raw, MAX_META_CHARS);
        self
    }

    /// `max_chars` caps the stored text length in Unicode scalar values. New fields default to
    /// 4,096 characters and clamp explicit limits at 65,536 characters.
    pub fn max_chars(mut self, max: usize) -> TextField {
        self.change_limit(max);
        self
    }

    /// `width` sets a fixed preferred width in logical points.
    pub fn width(mut self, width: f32) -> TextField {
        self.preferred_width = Some(non_neg(width));
        self.fill_width = false;
        self
    }

    /// `fill_width` expands this field to fill the maximum width given at layout.
    pub fn fill_width(mut self) -> TextField {
        self.fill_width = true;
        self
    }

    /// `read_only` configures whether edits are rejected while selection and copy stay active.
    pub fn read_only(mut self, read_only: bool) -> TextField {
        self.read_only = read_only;
        self
    }

    /// `disabled` configures whether this field rejects focus and interaction.
    pub fn disabled(mut self, disabled: bool) -> TextField {
        self.disabled = disabled;
        if disabled {
            self.dragging = false;
        }
        self
    }

    /// `required` marks this field as required for form submission.
    pub fn required(mut self, required: bool) -> TextField {
        self.required = required;
        self
    }

    /// `invalid` marks this field's value as failing validation.
    pub fn invalid(mut self, invalid: bool) -> TextField {
        self.invalid = invalid;
        self
    }

    /// `with_value` sets the initial text value, respecting any configured `max_chars`.
    pub fn with_value(mut self, value: impl Into<String>) -> TextField {
        self.set_value(value);
        self
    }

    /// `value` returns the raw committed UTF-8 string stored in this field.
    pub fn value(&self) -> &str {
        &self.buf.committed
    }

    /// `caret` returns the active caret offset in Unicode scalar values.
    pub fn caret(&self) -> usize {
        self.buf.active_caret()
    }

    /// `selection` returns the ordered active selection range in Unicode scalar values.
    pub fn selection(&self) -> (usize, usize) {
        self.buf.active_selection()
    }

    /// `on_change` registers the callback invoked whenever committed text changes.
    pub fn on_change(mut self, handler: impl FnMut(&str) + 'static) -> TextField {
        self.on_change = Some(Box::new(handler));
        self
    }

    pub(super) fn bump_edit(&mut self) -> bool {
        self.edit_epoch = self.edit_epoch.wrapping_add(1);
        if self.clear_invalid_on_edit && self.invalid {
            self.invalid = false;
            self.described_by = None;
            return true;
        }
        false
    }

    /// `end_composition` counts the end of a composition as an edit, whatever path ended it and
    /// whether or not the committed text changed, so state tied to the composition clears. It
    /// returns whether a composition ended.
    fn end_composition(&mut self, was_composing: bool, before: u64) -> bool {
        let ended = was_composing && !self.has_preedit();
        if ended && self.edit_epoch == before {
            self.bump_edit();
        }
        ended
    }

    pub(super) fn notify_change(&mut self) -> bool {
        let cleared = self.bump_edit();
        let Some(mut cb) = self.on_change.take() else {
            return cleared;
        };
        let result = catch_unwind(AssertUnwindSafe(|| cb(&self.buf.committed)));
        self.on_change = Some(cb);
        if let Err(payload) = result {
            resume_unwind(payload);
        }
        cleared
    }
}

impl Default for TextField {
    fn default() -> TextField {
        TextField::new()
    }
}

impl Widget for TextField {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.last_font_pt = cx.theme().font_size(TextStyle::Body);
        let max_w = non_neg(max.w);
        let max_h = non_neg(max.h);
        let line_h = non_neg(cx.line_height(TextStyle::Body));
        let w = if self.fill_width {
            max_w
        } else {
            self.preferred_width.unwrap_or(DEFAULT_WIDTH).min(max_w)
        };
        let h = (line_h + PAD_Y * 2.0).max(DEFAULT_TARGET_SIZE).min(max_h);
        self.size = self.layout_error(cx, w, h, max_h);
        let font = cx.fonts().for_style(TextStyle::Body);
        self.sync_scroll(font, self.last_font_pt);
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        self.paint_field(cx);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let composing = self.has_preedit();
        let before = self.edit_epoch;
        let handled = self.handle_event(cx, ev);
        // A form rebuilds its drafts and hints from its fields in layout, so the end of a mark needs
        // one even when no text changed. It can also replace an error with a longer privacy hint.
        if self.end_composition(composing, before) || (self.invalid && self.edit_epoch != before) {
            cx.request_layout(self);
        }
        handled
    }

    fn focusable(&self) -> bool {
        !self.disabled
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        // Publication follows the event drain. A prefill made by layout
        // can leave an error, but its speech must not escape into the next event.
        self.clear_pending_refusal();
        Some(self.build_a11y_node(builder))
    }

    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        value: Option<A11yValue>,
    ) -> A11yResult {
        let composing = self.has_preedit();
        let before = self.edit_epoch;
        let result = self.perform_a11y_action(id, action, value);
        let _ = self.end_composition(composing, before);
        result
    }

    fn take_effects(&mut self) -> Vec<crate::AppEffect> {
        self.take_refusal()
    }

    fn take_a11y_events(&mut self) -> Vec<crate::A11yEvent> {
        self.take_refusal_event()
    }

    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
