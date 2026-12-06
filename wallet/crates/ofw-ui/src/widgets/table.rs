//! This module provides [`Table`], a virtualized, sortable and keyboard-driven data table widget.
//!
//! Keyboard commands sort columns and resize them in fixed steps. The numeric width dialog waits
//! for Task 6, which adds dialogs to the toolkit.

mod a11y;
mod a11y_actions;
mod a11y_rows;
mod input;
mod model;
mod nav;
mod paint;
mod paint_marks;
mod scroll;
mod selection;
mod selection_range;
mod selection_scan;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use ofw_font::display_safe;

use self::a11y_actions::A11yTarget;
use self::a11y_rows::A11yCellCache;
use self::input::ResizeDrag;
pub use self::model::{
    Align, Column, TableModel, KEYBOARD_RESIZE_STEP, MAX_COLUMN_WIDTH, MIN_COLUMN_WIDTH,
};
use self::scroll::ScrollPos;
use self::selection::SelectionState;
use crate::access::{A11yAction, A11yBuilder, A11yResult, A11yValue, NodeId, SortDirection};
use crate::event::{Event, Handled};
use crate::geometry::{non_neg, Point, Size};
use crate::render::PaintCx;
use crate::theme::{TextStyle, DEFAULT_TARGET_SIZE, MIN_TARGET_SIZE};
use crate::widget::{EventCx, LayoutCx, Widget};

const DEFAULT_TABLE_NAME: &str = "Table";
const EMPTY_TABLE_STATUS: &str = "No rows";
const HEADER_VERTICAL_PAD: f32 = 14.0;
const ROW_VERTICAL_PAD: f32 = 12.0;
pub(super) const MAX_A11Y_NAME_CHARS: usize = 160;

type ActivateFn = Box<dyn FnMut(usize)>;
type ContextMenuFn = Box<dyn FnMut(usize, Point)>;

/// `Table` renders a sticky header row above virtualized, selectable data rows.
pub struct Table {
    id: NodeId,
    header_row_id: NodeId,
    name: String,
    status: Option<String>,
    columns: Vec<Column>,
    active_header: usize,
    model: Box<dyn TableModel>,
    sort: Option<(usize, SortDirection)>,
    last_layout_sort: Option<(usize, SortDirection)>,
    last_layout_rev: u64,
    rev_active_in_view: Cell<Option<bool>>,
    selection: RefCell<SelectionState>,
    scroll: ScrollPos,
    size: Size,
    header_height: f32,
    row_height: f32,
    resize_drag: Option<ResizeDrag>,
    a11y_targets: RefCell<BTreeMap<NodeId, A11yTarget>>,
    a11y_cells: RefCell<A11yCellCache>,
    window_origin: Cell<Point>,
    on_activate: Option<ActivateFn>,
    on_context_menu: Option<ContextMenuFn>,
}

impl Table {
    /// `new` constructs a table over `columns` and `model`.
    pub fn new(columns: Vec<Column>, model: Box<dyn TableModel>) -> Table {
        let (id, initial_rev) = (NodeId::next(), model.revision());
        let selection = SelectionState::new(model.as_ref());
        Table {
            id,
            header_row_id: id.derived_part(),
            name: DEFAULT_TABLE_NAME.to_string(),
            status: None,
            columns: columns.into_iter().map(Column::sanitized).collect(),
            active_header: 0,
            model,
            sort: None,
            last_layout_sort: None,
            last_layout_rev: initial_rev,
            rev_active_in_view: Cell::new(None),
            selection: RefCell::new(selection),
            scroll: ScrollPos::ZERO,
            size: Size::ZERO,
            header_height: DEFAULT_TARGET_SIZE,
            row_height: MIN_TARGET_SIZE,
            resize_drag: None,
            a11y_targets: RefCell::new(BTreeMap::new()),
            a11y_cells: RefCell::new(A11yCellCache::new(initial_rev)),
            window_origin: Cell::new(Point::ZERO),
            on_activate: None,
            on_context_menu: None,
        }
    }

    /// `with_id` assigns a persistent [`NodeId`] to this table widget and derives its header stop
    /// identifier from `id` so rebuilds with the same identifier keep header focus.
    pub fn with_id(mut self, id: NodeId) -> Table {
        self.id = id;
        self.header_row_id = id.derived_part();
        self
    }

    /// `with_name` sets the sanitized accessible name published on the table node.
    pub fn with_name(mut self, name: impl Into<String>) -> Table {
        let safe = display_safe(&name.into(), MAX_A11Y_NAME_CHARS);
        if !safe.trim().is_empty() {
            self.name = safe;
        }
        self
    }

    /// `status` sets an optional status message shown in place of body rows.
    pub fn status(mut self, status: Option<String>) -> Table {
        self.set_status(status);
        self
    }

    /// `set_status` replaces the optional status message shown in place of body rows.
    pub fn set_status(&mut self, status: Option<String>) {
        self.status = status
            .map(|text| display_safe(&text, MAX_A11Y_NAME_CHARS))
            .filter(|text| !text.trim().is_empty());
    }

    /// `on_activate` registers the callback invoked when `Enter` activates a row.
    pub fn on_activate(mut self, callback: impl FnMut(usize) + 'static) -> Table {
        self.on_activate = Some(Box::new(callback));
        self
    }

    /// `on_context_menu` registers the callback invoked with row index and window point.
    pub fn on_context_menu(mut self, callback: impl FnMut(usize, Point) + 'static) -> Table {
        self.on_context_menu = Some(Box::new(callback));
        self
    }

    /// `column_widths` returns the current width of every column in logical points.
    pub fn column_widths(&self) -> Vec<f32> {
        self.columns.iter().map(|col| col.width).collect()
    }

    /// `header_height` returns the laid-out height of the sticky header row in logical points.
    pub fn header_height(&self) -> f32 {
        self.header_height
    }

    /// `row_height` returns the laid-out height of one body row in logical points.
    pub fn row_height(&self) -> f32 {
        self.row_height
    }

    /// `sort_state` returns the active sorted column index and sort direction, if any.
    pub fn sort_state(&self) -> Option<(usize, SortDirection)> {
        self.sort
    }

    /// `scroll_offset` returns the vertical scroll offset in logical points.
    pub fn scroll_offset(&self) -> f64 {
        self.scroll.offset_f64(self.row_height)
    }

    /// `model` returns a shared reference to the underlying [`TableModel`].
    pub fn model(&self) -> &dyn TableModel {
        self.model.as_ref()
    }

    /// `model_mut` returns a mutable reference to the underlying [`TableModel`].
    pub fn model_mut(&mut self) -> &mut dyn TableModel {
        self.model.as_mut()
    }

    pub(super) fn body_height(&self) -> f32 {
        (self.size.h - self.header_height).max(0.0)
    }

    pub(super) fn body_visible(&self) -> bool {
        !self.size.is_empty() && self.body_height() > 0.0
    }

    /// `headers_visible` reports whether the header strip shows. A table of zero size paints no
    /// header, so its headers take no action.
    pub(super) fn headers_visible(&self) -> bool {
        !self.size.is_empty() && self.header_height.min(self.size.h) > 0.0
    }

    /// `rows_actionable` reports whether row commands may run. A status message or a hidden body
    /// leaves no row to act on, even before the next publish removes the rows.
    pub(super) fn rows_actionable(&self) -> bool {
        self.active_status().is_none() && self.body_visible()
    }

    pub(super) fn active_status(&self) -> Option<&str> {
        if let Some(status) = self.status.as_deref() {
            Some(status)
        } else if self.model.rows() == 0 {
            Some(EMPTY_TABLE_STATUS)
        } else {
            None
        }
    }
}

impl Widget for Table {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        let prev_geom = (self.size, self.header_height, self.row_height);
        let active_in_view = self.active_in_view_before_layout();
        let top_row = self.scroll.row;
        self.header_height = (cx.line_height(TextStyle::Strong) + HEADER_VERTICAL_PAD)
            .ceil()
            .max(DEFAULT_TARGET_SIZE);
        self.row_height = (cx.line_height(TextStyle::Body) + ROW_VERTICAL_PAD)
            .ceil()
            .max(MIN_TARGET_SIZE);
        self.size = Size::new(non_neg(max.w), non_neg(max.h));
        if self.floors_fit() || prev_geom.0.w.to_bits() != self.size.w.to_bits() {
            self.shrink_columns_to_fit();
        }
        self.apply_layout_scroll(prev_geom, active_in_view, top_row);
        self.last_layout_sort = self.sort;
        self.last_layout_rev = self.model.revision();
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        self.paint_table(cx);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.handle_event(cx, ev)
    }

    fn focusable(&self) -> bool {
        self.body_visible()
    }

    fn focus_stops(&self) -> Vec<NodeId> {
        if self.size.is_empty() {
            return Vec::new();
        }
        let mut stops = Vec::new();
        if !self.columns.is_empty() && self.header_height.min(self.size.h) > 0.0 {
            stops.push(self.header_row_id);
        }
        if self.body_height() > 0.0 {
            stops.push(self.id);
        }
        stops
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        self.build_table_a11y(builder)
    }

    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        value: Option<A11yValue>,
    ) -> A11yResult {
        self.perform_table_a11y(id, action, value)
    }

    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
