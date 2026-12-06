//! This module provides [`Table`], a virtualized, sortable and keyboard-driven data table widget.

mod a11y;
mod a11y_actions;
mod input;
mod model;
mod nav;
mod paint;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use self::a11y_actions::A11yTarget;
use self::input::ResizeDrag;
use self::model::RowRef;
pub use self::model::{Align, Column, TableModel};
use crate::access::{A11yAction, A11yBuilder, A11yResult, A11yValue, NodeId, SortDirection};
use crate::event::{Cursor, Event, Handled};
use crate::geometry::{non_neg, Point, Size};
use crate::render::PaintCx;
use crate::theme::{TextStyle, DEFAULT_TARGET_SIZE, MIN_TARGET_SIZE};
use crate::widget::{EventCx, LayoutCx, Widget};

const DEFAULT_TABLE_NAME: &str = "Table";
const EMPTY_TABLE_STATUS: &str = "No rows";
const HEADER_VERTICAL_PAD: f32 = 14.0;
const ROW_VERTICAL_PAD: f32 = 12.0;
const LINEAR_SCAN_THRESHOLD: usize = 64;

type ActivateFn = Box<dyn FnMut(usize)>;
type ContextMenuFn = Box<dyn FnMut(usize, Point)>;

/// `Table` renders a sticky header row above virtualized, selectable data rows.
pub struct Table {
    id: NodeId,
    name: String,
    columns: Vec<Column>,
    model: Box<dyn TableModel>,
    sort: Option<(usize, SortDirection)>,
    selected: BTreeSet<u64>,
    active: Option<RowRef>,
    anchor: Option<RowRef>,
    scroll_y: f32,
    size: Size,
    header_height: f32,
    row_height: f32,
    resize_drag: Option<ResizeDrag>,
    hover_cursor: Cursor,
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
            name: DEFAULT_TABLE_NAME.to_string(),
            columns: columns.into_iter().map(Column::sanitized).collect(),
            model,
            sort: None,
            selected: BTreeSet::new(),
            active,
            anchor: None,
            scroll_y: 0.0,
            size: Size::ZERO,
            header_height: DEFAULT_TARGET_SIZE,
            row_height: MIN_TARGET_SIZE,
            resize_drag: None,
            hover_cursor: Cursor::Default,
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

    /// `selected` returns the currently selected zero-based row indices in ascending order.
    pub fn selected(&self) -> Vec<usize> {
        if self.selected.is_empty() || self.model.rows() == 0 {
            return Vec::new();
        }
        if self.selected.len() <= LINEAR_SCAN_THRESHOLD {
            let mut rows: Vec<usize> = self
                .selected
                .iter()
                .filter_map(|&key| self.model.row_for_key(key))
                .filter(|&row| row < self.model.rows())
                .collect();
            rows.sort_unstable();
            rows.dedup();
            return rows;
        }
        self.scan_selected_rows().0
    }

    /// `selected_keys` returns the durable row keys currently selected in the model.
    pub fn selected_keys(&self) -> Vec<u64> {
        if self.selected.is_empty() || self.model.rows() == 0 {
            return Vec::new();
        }
        if self.selected.len() <= LINEAR_SCAN_THRESHOLD {
            return self
                .selected
                .iter()
                .copied()
                .filter(|&key| self.model.row_for_key(key).is_some())
                .collect();
        }
        self.scan_selected_rows().1.into_iter().collect()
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

    fn scan_selected_rows(&self) -> (Vec<usize>, BTreeSet<u64>) {
        let mut rows = Vec::new();
        let mut live_keys = BTreeSet::new();
        for row in 0..self.model.rows() {
            let key = self.model.row_key(row);
            if self.selected.contains(&key) && live_keys.insert(key) {
                rows.push(row);
            }
        }
        (rows, live_keys)
    }

    fn prune_selected(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        if self.model.rows() == 0 {
            self.selected.clear();
            return;
        }
        if self.selected.len() <= LINEAR_SCAN_THRESHOLD {
            self.selected
                .retain(|&key| self.model.row_for_key(key).is_some());
        } else {
            self.selected = self.scan_selected_rows().1;
        }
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
        self.header_height = (cx.line_height(TextStyle::Strong) + HEADER_VERTICAL_PAD)
            .ceil()
            .max(DEFAULT_TARGET_SIZE);
        self.row_height = (cx.line_height(TextStyle::Body) + ROW_VERTICAL_PAD)
            .ceil()
            .max(MIN_TARGET_SIZE);
        self.size = Size::new(non_neg(max.w), non_neg(max.h));
        self.reconcile_bounds();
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
