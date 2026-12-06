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
mod selection;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use self::a11y_actions::A11yTarget;
use self::input::ResizeDrag;
use self::model::RowRef;
pub use self::model::{
    Align, Column, TableModel, KEYBOARD_RESIZE_STEP, MAX_COLUMN_WIDTH, MIN_COLUMN_WIDTH,
};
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
const MAX_COL_COORD: f64 = 1.0e12;

type ActivateFn = Box<dyn FnMut(usize)>;
type ContextMenuFn = Box<dyn FnMut(usize, Point)>;

/// `Table` renders a sticky header row above virtualized, selectable data rows.
pub struct Table {
    id: NodeId,
    header_row_id: NodeId,
    name: String,
    columns: Vec<Column>,
    active_header: usize,
    model: Box<dyn TableModel>,
    sort: Option<(usize, SortDirection)>,
    selected: BTreeSet<u64>,
    active: Option<RowRef>,
    anchor: Option<RowRef>,
    scroll_y: f32,
    preserve_scroll_once: bool,
    size: Size,
    header_height: f32,
    row_height: f32,
    resize_drag: Option<ResizeDrag>,
    owns_cursor: bool,
    a11y_targets: RefCell<BTreeMap<NodeId, A11yTarget>>,
    window_origin: Cell<Point>,
    on_activate: Option<ActivateFn>,
    on_context_menu: Option<ContextMenuFn>,
}

impl Table {
    /// `new` constructs a table over `columns` and `model`.
    pub fn new(columns: Vec<Column>, model: Box<dyn TableModel>) -> Table {
        let active = (model.rows() > 0).then(|| RowRef {
            row: 0,
            key: model.row_key(0),
        });
        Table {
            id: NodeId::next(),
            header_row_id: NodeId::next(),
            name: DEFAULT_TABLE_NAME.to_string(),
            columns: columns.into_iter().map(Column::sanitized).collect(),
            active_header: 0,
            model,
            sort: None,
            selected: BTreeSet::new(),
            active,
            anchor: None,
            scroll_y: 0.0,
            preserve_scroll_once: false,
            size: Size::ZERO,
            header_height: DEFAULT_TARGET_SIZE,
            row_height: MIN_TARGET_SIZE,
            resize_drag: None,
            owns_cursor: false,
            a11y_targets: RefCell::new(BTreeMap::new()),
            window_origin: Cell::new(Point::ZERO),
            on_activate: None,
            on_context_menu: None,
        }
    }

    /// `with_id` assigns a persistent [`NodeId`] to this table widget.
    pub fn with_id(mut self, id: NodeId) -> Table {
        self.id = id;
        self
    }

    /// `with_name` sets the accessible name published on the table node.
    pub fn with_name(mut self, name: impl Into<String>) -> Table {
        let candidate = name.into();
        if !candidate.trim().is_empty() {
            self.name = candidate;
        }
        self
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
    pub fn scroll_offset(&self) -> f32 {
        self.scroll_y
    }

    /// `model` returns a shared reference to the underlying [`TableModel`].
    pub fn model(&self) -> &dyn TableModel {
        self.model.as_ref()
    }

    /// `model_mut` returns a mutable reference to the underlying [`TableModel`].
    pub fn model_mut(&mut self) -> &mut dyn TableModel {
        self.model.as_mut()
    }

    fn body_height(&self) -> f32 {
        (self.size.h - self.header_height).max(0.0)
    }

    pub(super) fn column_left_f64(&self, col: usize) -> f64 {
        self.columns[..col].iter().map(|c| f64::from(c.width)).sum()
    }

    pub(super) fn column_x(&self, raw_x: f64) -> f32 {
        raw_x.clamp(0.0, MAX_COL_COORD) as f32
    }

    pub(super) fn clamp_column_width(&self, col: usize, candidate: f64) -> f32 {
        let min_w = f64::from(
            self.columns[col]
                .min_width
                .clamp(MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH),
        );
        let left_x = self.column_left_f64(col);
        // Keep the dragged right edge inside the table so the edge remains grabbable.
        let table_limit = (f64::from(self.size.w) - left_x).max(min_w);
        let max_w = f64::from(MAX_COLUMN_WIDTH).min(table_limit);
        if !candidate.is_finite() {
            return self.columns[col].width.clamp(min_w as f32, max_w as f32);
        }
        candidate.clamp(min_w, max_w) as f32
    }

    pub(super) fn resize_column_by(&mut self, col: usize, delta: f32) -> bool {
        if col >= self.columns.len() {
            return false;
        }
        let candidate = f64::from(self.columns[col].width) + f64::from(delta);
        let next = self.clamp_column_width(col, candidate);
        let changed = next.to_bits() != self.columns[col].width.to_bits();
        self.columns[col].width = next;
        changed
    }

    fn max_scroll_y(&self) -> f32 {
        let content = f64::from(self.row_height) * self.model.rows() as f64;
        (content - f64::from(self.body_height()))
            .max(0.0)
            .min(f64::from(f32::MAX)) as f32
    }

    fn visible_row_range(&self) -> Range<usize> {
        let total = self.model.rows();
        let body_h = self.body_height();
        if total == 0 || body_h <= 0.0 || self.row_height <= 0.0 {
            return 0..0;
        }
        let rh = f64::from(self.row_height);
        let y0 = f64::from(self.scroll_y).max(0.0);
        let y1 = y0 + f64::from(body_h);
        let start = (y0 / rh).floor() as usize;
        let end = (y1 / rh).ceil() as usize;
        start.min(total)..end.min(total)
    }

    fn reconcile_bounds(&mut self) {
        self.sync_row_refs();
        self.prune_selected();
        self.scroll_y = non_neg(self.scroll_y).min(self.max_scroll_y());
    }
}

impl Widget for Table {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        let prev = (self.size, self.header_height, self.row_height);
        self.header_height = (cx.line_height(TextStyle::Strong) + HEADER_VERTICAL_PAD)
            .ceil()
            .max(DEFAULT_TARGET_SIZE);
        self.row_height = (cx.line_height(TextStyle::Body) + ROW_VERTICAL_PAD)
            .ceil()
            .max(MIN_TARGET_SIZE);
        self.size = Size::new(non_neg(max.w), non_neg(max.h));
        self.reconcile_bounds();
        let geometry_changed = prev != (self.size, self.header_height, self.row_height);
        let keep_scroll = std::mem::take(&mut self.preserve_scroll_once) && !geometry_changed;
        if !keep_scroll {
            self.scroll_active_into_view();
        }
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        self.paint_table(cx);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.handle_event(cx, ev)
    }

    fn focusable(&self) -> bool {
        true
    }

    fn focus_stops(&self) -> Vec<NodeId> {
        if self.columns.is_empty() {
            vec![self.id]
        } else {
            vec![self.header_row_id, self.id]
        }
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
