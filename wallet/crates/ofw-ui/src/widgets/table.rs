//! This module provides [`Table`], a virtualized, sortable and keyboard-driven data table widget.
//!
//! Keyboard commands sort columns, resize them in fixed steps and request the numeric width dialog.

mod a11y;
mod a11y_actions;
mod a11y_rows;
mod horizontal;
mod input;
mod model;
mod nav;
mod paint;
mod paint_marks;
mod scroll;
mod selection;
mod selection_range;
mod selection_scan;
mod width;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use crate::access_escape::paint_label;

use self::a11y_actions::A11yTarget;
use self::a11y_rows::A11yCellCache;
use self::input::ResizeDrag;
pub use self::model::{
    Align, Column, TableModel, KEYBOARD_RESIZE_STEP, MAX_COLUMN_WIDTH, MIN_COLUMN_WIDTH,
};
use self::scroll::ScrollPos;
use self::selection::SelectionState;
pub use self::width::SET_COLUMN_WIDTH_ACTION;
use crate::access::{A11yAction, A11yBuilder, A11yResult, A11yValue, NodeId, SortDirection};
use crate::event::{Event, Handled};
use crate::geometry::{non_neg, Point, Size};
use crate::render::PaintCx;
use crate::theme::{TextStyle, DEFAULT_TARGET_SIZE, MIN_TARGET_SIZE};
use crate::widget::{EventCx, LayoutCx, Widget};

const MAX_DIALOG_ROWS: usize = 12;
const DEFAULT_TABLE_NAME: &str = "Table";
const HEADER_VERTICAL_PAD: f32 = 14.0;
const ROW_VERTICAL_PAD: f32 = 12.0;
pub(super) const MAX_A11Y_NAME_CHARS: usize = 160;

type ActivateFn = Box<dyn FnMut(usize)>;
type ContextMenuFn = Box<dyn FnMut(usize, Point)>;
type HeaderWidthFn = Box<dyn FnMut(usize, f32)>;

/// `Table` renders a sticky header row above virtualized, selectable data rows.
pub struct Table {
    id: NodeId,
    header_row_id: NodeId,
    name: crate::A11yText,
    status: Option<(String, crate::A11yText)>,
    columns: Vec<Column>,
    active_header: usize,
    horizontal: horizontal::Horizontal,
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
    relayout_on_input: bool,
    on_activate: Option<ActivateFn>,
    on_context_menu: Option<ContextMenuFn>,
    on_header_width_request: Option<HeaderWidthFn>,
}

impl Table {
    /// `new` constructs a table over `columns` and `model`.
    pub fn new(columns: Vec<Column>, model: Box<dyn TableModel>) -> Table {
        let (id, initial_rev) = (NodeId::next(), model.revision());
        Table {
            id,
            header_row_id: id.derived_part(),
            name: DEFAULT_TABLE_NAME.into(),
            status: None,
            columns: columns.into_iter().map(Column::sanitized).collect(),
            active_header: 0,
            horizontal: Default::default(),
            selection: RefCell::new(SelectionState::new(model.as_ref())),
            model,
            sort: None,
            last_layout_sort: None,
            last_layout_rev: initial_rev,
            rev_active_in_view: Cell::new(None),
            scroll: ScrollPos::ZERO,
            size: Size::ZERO,
            header_height: DEFAULT_TARGET_SIZE,
            row_height: MIN_TARGET_SIZE,
            resize_drag: None,
            a11y_targets: RefCell::new(BTreeMap::new()),
            a11y_cells: RefCell::new(A11yCellCache::new(initial_rev)),
            window_origin: Cell::new(Point::ZERO),
            relayout_on_input: false,
            on_activate: None,
            on_context_menu: None,
            on_header_width_request: None,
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
        let safe = crate::access_escape::a11y_label(&name.into(), "");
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
        self.status = status.and_then(|raw| {
            let paint = paint_label(&raw, MAX_A11Y_NAME_CHARS);
            let speech = crate::access_escape::a11y_label(&raw, "");
            (!paint.trim().is_empty()).then_some((paint, speech))
        });
    }

    /// Request layout after a handled key or pointer press, so dependent controls
    /// can follow the selection or open a row menu. Accessibility already lays out.
    pub fn relayout_on_input(mut self, enabled: bool) -> Self {
        self.relayout_on_input = enabled;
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
        let max_h = non_neg(max.h);
        let h = if cx.is_dialog_content() {
            let rows = self.model.rows().clamp(1, MAX_DIALOG_ROWS) as f32;
            (self.header_height + rows * self.row_height).min(max_h)
        } else {
            max_h
        };
        self.size = Size::new(non_neg(max.w), h);
        if self.horizontal.enabled {
            self.measure_columns(cx);
        } else if self.floors_fit() || prev_geom.0.w.to_bits() != self.size.w.to_bits() {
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
        let result = self.handle_event(cx, ev);
        if self.relayout_on_input
            && result.is_handled()
            && matches!(ev, Event::Key { down: true, .. } | Event::MouseDown { .. })
        {
            cx.request_layout(self);
        }
        result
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
