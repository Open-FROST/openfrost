//! This module implements [`ColumnWidthDialog`], the numeric column-width editor that pairs with
//! [`crate::widgets::table::Table`].

use std::cell::Cell;
use std::rc::Rc;

use super::column_width_submit::{build_controls, parse_width_in, submit_width, SharedState};
use super::column_width_view::format_prompt;
use crate::access::{A11yAction, A11yBuilder, A11yResult, A11yValue, NodeId};
use crate::event::{Event, Handled, Key};
use crate::flex_axis::event_point;
use crate::geometry::{Rect, Size};
use crate::render::PaintCx;
use crate::widget::{EventCx, LayoutCx, Widget};
use crate::widgets::table::{MAX_COLUMN_WIDTH, MIN_COLUMN_WIDTH};
use crate::widgets::{Button, TextField};

const DEFAULT_WIDTH: f32 = 120.0;
const INVALID_WIDTH_MSG: &str = "Enter a whole number from 16 to 4096 points.";

/// `ColumnWidthDialog` edits a table column's width in whole logical points between
/// [`MIN_COLUMN_WIDTH`] and [`MAX_COLUMN_WIDTH`].
pub struct ColumnWidthDialog {
    pub(super) id: NodeId,
    pub(super) error_id: NodeId,
    pub(super) column_name: String,
    pub(super) prompt: String,
    pub(super) prompt_lines: Vec<String>,
    pub(super) error_lines: Vec<String>,
    pub(super) field: TextField,
    pub(super) confirm: Button,
    pub(super) cancel: Button,
    pub(super) shared: Rc<SharedState>,
    pub(super) last_epoch: Cell<u64>,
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
        let initial = initial_width(current_width);
        let range = Some((MIN_COLUMN_WIDTH as u32, MAX_COLUMN_WIDTH as u32));
        let shared = SharedState::new(initial, range);
        let (field, confirm, cancel) = build_controls(&shared, &initial.to_string());
        let last_epoch = Cell::new(field.edit_epoch());
        let name = column_name.into();
        ColumnWidthDialog {
            id: NodeId::next(),
            error_id: NodeId::next(),
            prompt: format_prompt(&name, range),
            column_name: name,
            prompt_lines: Vec::new(),
            error_lines: Vec::new(),
            field,
            confirm,
            cancel,
            shared,
            last_epoch,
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

    /// Check edits to the width field before the dialog receives them.
    pub fn with_validator(
        mut self,
        check: crate::widgets::text_field::TextValidator,
        decoders: &'static [crate::widgets::text_field::TextDecoder],
    ) -> Self {
        self.field = self.field.with_validator(check).with_decoders(decoders);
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

    /// `with_range` narrows the accepted whole-point range inside the global column bounds.
    pub fn with_range(mut self, min_width: f32, max_width: f32) -> ColumnWidthDialog {
        let lo = if min_width.is_finite() {
            min_width.max(MIN_COLUMN_WIDTH)
        } else {
            MIN_COLUMN_WIDTH
        };
        let hi = if max_width.is_finite() {
            max_width.min(MAX_COLUMN_WIDTH)
        } else {
            MAX_COLUMN_WIDTH
        };
        let range = if lo <= hi {
            let (min_u, max_u) = (lo.ceil() as u32, hi.floor() as u32);
            (min_u <= max_u).then_some((min_u, max_u))
        } else {
            None
        };
        self.shared.range.set(range);
        self.prompt = format_prompt(&self.column_name, range);
        self
    }

    /// `on_confirm` registers the handler invoked with the active caller widget and validated
    /// width in logical points.
    pub fn on_confirm(
        self,
        handler: impl FnMut(&dyn Widget, f32, &mut EventCx) + 'static,
    ) -> ColumnWidthDialog {
        *self.shared.on_confirm.borrow_mut() = Some(Box::new(handler));
        self
    }

    /// `on_cancel` registers the handler invoked with the active caller widget when the user
    /// activates `Cancel`.
    pub fn on_cancel(
        self,
        handler: impl FnMut(&dyn Widget, &mut EventCx) + 'static,
    ) -> ColumnWidthDialog {
        *self.shared.on_cancel.borrow_mut() = Some(Box::new(handler));
        self
    }

    /// `error_message` returns the current validation error message, if any.
    pub fn error_message(&self) -> Option<String> {
        self.shared.error.borrow().clone()
    }

    /// `parse_width` validates an ASCII integer width inside `MIN_COLUMN_WIDTH..=MAX_COLUMN_WIDTH`.
    pub fn parse_width(raw: &str) -> Result<f32, &'static str> {
        parse_width_in(
            raw,
            Some((MIN_COLUMN_WIDTH as u32, MAX_COLUMN_WIDTH as u32)),
        )
        .map_err(|_| INVALID_WIDTH_MSG)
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
                let _ = self.field.materialize_preedit();
                self.sync_from_field();
                submit_width(&self.shared, self, cx);
                self.sync_from_field();
                self.sync_field_invalid();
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
    pub(super) fn sync_from_field(&self) {
        *self.shared.text.borrow_mut() = self.field.value().to_string();
        self.shared.preedit.set(self.field.has_preedit());
        let epoch = self.field.edit_epoch();
        if self.shared.error_fresh.replace(false) {
            self.last_epoch.set(epoch);
        } else if epoch != self.last_epoch.get() {
            self.last_epoch.set(epoch);
            self.shared.invalid.set(false);
            *self.shared.error.borrow_mut() = None;
        }
    }

    pub(super) fn sync_field_invalid(&mut self) {
        let invalid = self.shared.invalid.get();
        self.field.set_invalid(invalid);
        self.field
            .set_described_by(invalid.then_some(self.error_id));
    }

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

fn initial_width(current_width: f32) -> u32 {
    let safe_w = if current_width.is_finite() {
        current_width
    } else {
        DEFAULT_WIDTH
    };
    safe_w.clamp(MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH).round() as u32
}
