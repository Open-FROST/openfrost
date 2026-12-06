//! This module provides [`Table`], a virtualized, sortable and keyboard-driven data table widget.

mod paint;

use std::collections::BTreeSet;
use std::ops::Range;

use crate::access::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, NodeId, Role, SortDirection, States,
    TableInfo,
};
use crate::event::{Event, Handled};
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::{TextStyle, DEFAULT_TARGET_SIZE, MIN_TARGET_SIZE};
use crate::widget::{EventCx, LayoutCx, Widget};

pub(super) const DEFAULT_TABLE_NAME: &str = "Table";
pub(super) const EMPTY_TABLE_STATUS: &str = "No rows";
const HEADER_VERTICAL_PAD: f32 = 14.0;
const ROW_VERTICAL_PAD: f32 = 12.0;

type ActivateFn = Box<dyn FnMut(usize)>;
type ContextMenuFn = Box<dyn FnMut(usize, Point)>;

/// `Align` sets horizontal text alignment inside a table [`Column`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// Text aligns against the leading left edge of the cell.
    #[default]
    Left,
    /// Text centers horizontally across the cell width.
    Center,
    /// Text aligns against the trailing right edge of the cell.
    Right,
}

/// `Column` configures the title, width bounds, alignment and sort support of one table column.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// This string gives the visible header label and accessible header name.
    pub title: String,
    /// This measurement gives the current column width in logical points.
    pub width: f32,
    /// This measurement sets the smallest width allowed during column resizing.
    pub min_width: f32,
    /// This setting controls horizontal alignment of header and body text.
    pub align: Align,
    /// This flag enables sorting when the user activates the column header.
    pub sortable: bool,
}

impl Column {
    pub(super) fn sanitized(mut self) -> Column {
        self.min_width = non_neg(self.min_width);
        self.width = non_neg(self.width).max(self.min_width);
        self
    }
}

/// `TableModel` supplies logical row counts, durable row keys, cell text and sorting for [`Table`].
pub trait TableModel {
    /// `rows` returns the total number of logical rows in the data source.
    fn rows(&self) -> usize;

    /// `row_key` returns the durable record identifier for logical `row`.
    fn row_key(&self, row: usize) -> u64;

    /// `cell` returns the complete unformatted text for logical `row` and `col`.
    fn cell(&self, row: usize, col: usize) -> String;

    /// `sort` reorders the model by `col` in ascending or descending order.
    fn sort(&mut self, col: usize, ascending: bool);
}

/// `Table` renders a sticky header row above virtualized, selectable data rows.
pub struct Table {
    pub(super) id: NodeId,
    pub(super) name: String,
    pub(super) columns: Vec<Column>,
    pub(super) model: Box<dyn TableModel>,
    pub(super) sort: Option<(usize, SortDirection)>,
    pub(super) selected: BTreeSet<usize>,
    pub(super) active: Option<usize>,
    pub(super) scroll_y: f32,
    pub(super) size: Size,
    pub(super) header_height: f32,
    pub(super) row_height: f32,
    pub(super) on_activate: Option<ActivateFn>,
    pub(super) on_context_menu: Option<ContextMenuFn>,
}

impl Table {
    /// `new` constructs a table over `columns` and `model`.
    pub fn new(columns: Vec<Column>, model: Box<dyn TableModel>) -> Table {
        let active = (model.rows() > 0).then_some(0);
        Table {
            id: NodeId::next(),
            name: DEFAULT_TABLE_NAME.to_string(),
            columns: columns.into_iter().map(Column::sanitized).collect(),
            model,
            sort: None,
            selected: BTreeSet::new(),
            active,
            scroll_y: 0.0,
            size: Size::ZERO,
            header_height: DEFAULT_TARGET_SIZE,
            row_height: MIN_TARGET_SIZE,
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
        self.selected.iter().copied().collect()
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

    pub(super) fn body_height(&self) -> f32 {
        (self.size.h - self.header_height).max(0.0)
    }

    pub(super) fn max_scroll_y(&self) -> f32 {
        let content = f64::from(self.row_height) * self.model.rows() as f64;
        (content - f64::from(self.body_height()))
            .max(0.0)
            .min(f64::from(f32::MAX)) as f32
    }

    pub(super) fn visible_row_range(&self) -> Range<usize> {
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
        let total = self.model.rows();
        self.selected.retain(|&row| row < total);
        self.active = match (self.active, total) {
            (_, 0) => None,
            (Some(row), _) => Some(row.min(total - 1)),
            (None, _) => Some(0),
        };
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
        if let Event::Scroll { dy, at, .. } = *ev {
            let bounds = Rect::from_origin_size(Point::ZERO, self.size);
            if bounds.contains(at) && dy.is_finite() {
                let next = (self.scroll_y + dy).clamp(0.0, self.max_scroll_y());
                if next.to_bits() != self.scroll_y.to_bits() {
                    self.scroll_y = next;
                    cx.request_redraw();
                }
                return Handled::Yes;
            }
        }
        Handled::No
    }

    fn focusable(&self) -> bool {
        true
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.id, Role::Table, &self.name, builder.bounds(self.size));
        node.states = States::FOCUSABLE | States::MULTISELECTABLE;
        if self.model.rows() == 0 {
            node.description = Some(EMPTY_TABLE_STATUS.to_string());
        }
        node.table_info = Some(TableInfo {
            rows: self.model.rows(),
            cols: self.columns.len(),
            row: None,
            col: None,
            row_span: 1,
            col_span: 1,
            sort: None,
        });
        Some(builder.add_leaf(node))
    }

    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _v: Option<A11yValue>,
    ) -> A11yResult {
        if id == self.id && action == A11yAction::Focus {
            return A11yResult::Handled;
        }
        A11yResult::Unsupported
    }

    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
