//! This module implements [`ColumnWidthDialog`], the numeric column-width editor that pairs with
//! [`crate::widgets::table::Table`].

use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::rc::Rc;

use ofw_font::display_safe;

use crate::access::{A11yAction, A11yBuilder, A11yResult, A11yValue, Announcement, NodeId};
use crate::event::{Event, Handled, Key};
use crate::flex_axis::event_point;
use crate::geometry::{Rect, Size};
use crate::render::PaintCx;
use crate::widget::{EventCx, LayoutCx, Widget};
use crate::widgets::table::{MAX_COLUMN_WIDTH, MIN_COLUMN_WIDTH};
use crate::widgets::{Button, TextField};

const MAX_NAME_CHARS: usize = 160;
const INVALID_WIDTH_MSG: &str = "Enter a whole number from 16 to 4096 points.";

type ConfirmFn = Box<dyn FnMut(f32, &mut EventCx)>;
type CancelFn = Box<dyn FnMut(&mut EventCx)>;

#[derive(Default)]
pub(super) struct SharedState {
    pub(super) text: RefCell<String>,
    pub(super) error: RefCell<Option<String>>,
    pub(super) invalid: Cell<bool>,
    pub(super) on_confirm: RefCell<Option<ConfirmFn>>,
    pub(super) on_cancel: RefCell<Option<CancelFn>>,
}

/// `ColumnWidthDialog` edits a table column's width in whole logical points between
/// [`MIN_COLUMN_WIDTH`] and [`MAX_COLUMN_WIDTH`].
pub struct ColumnWidthDialog {
    pub(super) id: NodeId,
    pub(super) prompt: String,
    pub(super) field: TextField,
    pub(super) confirm: Button,
    pub(super) cancel: Button,
    pub(super) shared: Rc<SharedState>,
    pub(super) size: Size,
    pub(super) prompt_rect: Rect,
    pub(super) field_rect: Rect,
    pub(super) error_rect: Rect,
    pub(super) confirm_rect: Rect,
    pub(super) cancel_rect: Rect,
}

impl ColumnWidthDialog {
    /// `new` constructs a numeric column-width editor prefilled with `current_width`.
    pub fn new(column_name: impl Into<String>, current_width: f32) -> ColumnWidthDialog {
        let initial = current_width
            .clamp(MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH)
            .round() as u32;
        let shared = Rc::new(SharedState {
            text: RefCell::new(initial.to_string()),
            ..SharedState::default()
        });
        let (field, confirm, cancel) = build_controls(&shared, &initial.to_string());
        ColumnWidthDialog {
            id: NodeId::next(),
            prompt: format_prompt(&column_name.into()),
            field,
            confirm,
            cancel,
            shared,
            size: Size::ZERO,
            prompt_rect: Rect::ZERO,
            field_rect: Rect::ZERO,
            error_rect: Rect::ZERO,
            confirm_rect: Rect::ZERO,
            cancel_rect: Rect::ZERO,
        }
    }

    /// `with_id` assigns an explicit [`NodeId`] to this dialog content group.
    pub fn with_id(mut self, id: NodeId) -> ColumnWidthDialog {
        self.id = id;
        self
    }

    /// `field_id` assigns an explicit [`NodeId`] to the numeric width [`TextField`].
    pub fn field_id(mut self, id: NodeId) -> ColumnWidthDialog {
        self.field = self.field.with_id(id);
        self
    }

    /// `confirm_id` assigns an explicit [`NodeId`] to the primary `Apply` [`Button`].
    pub fn confirm_id(mut self, id: NodeId) -> ColumnWidthDialog {
        self.confirm = self.confirm.with_id(id);
        self
    }

    /// `cancel_id` assigns an explicit [`NodeId`] to the `Cancel` [`Button`].
    pub fn cancel_id(mut self, id: NodeId) -> ColumnWidthDialog {
        self.cancel = self.cancel.with_id(id);
        self
    }

    /// `on_confirm` registers the handler invoked with the validated width in logical points.
    pub fn on_confirm(self, handler: impl FnMut(f32, &mut EventCx) + 'static) -> ColumnWidthDialog {
        *self.shared.on_confirm.borrow_mut() = Some(Box::new(handler));
        self
    }

    /// `on_cancel` registers the handler invoked when the user activates `Cancel`.
    pub fn on_cancel(self, handler: impl FnMut(&mut EventCx) + 'static) -> ColumnWidthDialog {
        *self.shared.on_cancel.borrow_mut() = Some(Box::new(handler));
        self
    }

    /// `error_message` returns the current validation error message, if any.
    pub fn error_message(&self) -> Option<String> {
        self.shared.error.borrow().clone()
    }

    /// `parse_width` validates an ASCII integer width inside `MIN_COLUMN_WIDTH..=MAX_COLUMN_WIDTH`.
    pub fn parse_width(raw: &str) -> Result<f32, &'static str> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
            return Err(INVALID_WIDTH_MSG);
        }
        let parsed: u32 = trimmed.parse().map_err(|_| INVALID_WIDTH_MSG)?;
        let range = (MIN_COLUMN_WIDTH as u32)..=(MAX_COLUMN_WIDTH as u32);
        range
            .contains(&parsed)
            .then_some(parsed as f32)
            .ok_or(INVALID_WIDTH_MSG)
    }
}

impl Widget for ColumnWidthDialog {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.layout_view(cx, max)
    }

    fn paint(&self, cx: &mut PaintCx) {
        self.paint_view(cx);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) {
            return Handled::No;
        }
        if let Event::Key {
            key: Key::Enter,
            mods,
            down: true,
        } = *ev
        {
            if !mods.any() && cx.is_focused(self, self.field.id()) {
                submit_width(&self.shared, self, cx);
                self.field.set_invalid(self.shared.invalid.get());
                return Handled::Yes;
            }
        }
        self.dispatch_pointer(cx, ev)
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        self.build_view_a11y(builder)
    }

    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }

    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.field, &self.cancel, &self.confirm]
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.field, &mut self.cancel, &mut self.confirm]
    }
}

impl ColumnWidthDialog {
    fn dispatch_pointer(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let Some(at) = event_point(ev) else {
            return Handled::No;
        };
        if self.field_rect.contains(at) {
            return cx.dispatch_child(self.field_rect, &mut self.field, ev);
        }
        if self.cancel_rect.contains(at) {
            return cx.dispatch_child(self.cancel_rect, &mut self.cancel, ev);
        }
        if self.confirm_rect.contains(at) {
            return cx.dispatch_child(self.confirm_rect, &mut self.confirm, ev);
        }
        Handled::No
    }
}

fn format_prompt(raw: &str) -> String {
    let safe = display_safe(raw, MAX_NAME_CHARS);
    if safe.trim().is_empty() {
        "Column width in logical points (16 to 4096)".to_string()
    } else {
        format!("Width for {safe} in logical points (16 to 4096)")
    }
}

fn build_controls(shared: &Rc<SharedState>, initial: &str) -> (TextField, Button, Button) {
    let (s1, s2, s3) = (shared.clone(), shared.clone(), shared.clone());
    let field = TextField::new()
        .with_name("Column width in points")
        .with_value(initial)
        .fill_width()
        .on_change(move |t| *s1.text.borrow_mut() = t.to_string());
    let confirm = Button::new("Apply")
        .primary()
        .on_press(move |btn, cx| submit_width(&s2, btn, cx));
    let cancel = Button::new("Cancel").on_press(move |_, cx| invoke_cancel(&s3, cx));
    (field, confirm, cancel)
}

fn submit_width(shared: &SharedState, caller: &dyn Widget, cx: &mut EventCx) {
    let raw = shared.text.borrow().clone();
    match ColumnWidthDialog::parse_width(&raw) {
        Ok(width) => {
            shared.invalid.set(false);
            *shared.error.borrow_mut() = None;
            let cb = shared.on_confirm.borrow_mut().take();
            if let Some(mut cb) = cb {
                let res = catch_unwind(AssertUnwindSafe(|| cb(width, cx)));
                *shared.on_confirm.borrow_mut() = Some(cb);
                if let Err(payload) = res {
                    resume_unwind(payload);
                }
            }
        }
        Err(msg) => {
            shared.invalid.set(true);
            *shared.error.borrow_mut() = Some(msg.to_string());
            cx.announce(caller, Announcement::polite(msg));
        }
    }
    cx.request_layout(caller);
}

fn invoke_cancel(shared: &SharedState, cx: &mut EventCx) {
    let cb = shared.on_cancel.borrow_mut().take();
    if let Some(mut cb) = cb {
        let res = catch_unwind(AssertUnwindSafe(|| cb(cx)));
        *shared.on_cancel.borrow_mut() = Some(cb);
        if let Err(payload) = res {
            resume_unwind(payload);
        }
    }
}
