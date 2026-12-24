//! This module implements modal [`Dialog`] hosts and re-exports [`DialogKind`] and
//! [`ColumnWidthDialog`].

mod column_width;
mod column_width_submit;
mod column_width_view;
mod heading;
mod pane;
mod scroll;
pub use pane::ScrollPane;
mod sheet;
mod sheet_nav;
mod sheet_view;

pub use self::column_width::ColumnWidthDialog;
pub(crate) use self::heading::offer_fallback_headings;
pub(crate) use self::scroll::{scroll_dialogs_for_focus, Reveal};
use self::sheet::DialogSheet;
use crate::access::{A11yAction, A11yBuilder, A11yResult, A11yValue, NodeId};
use crate::event::{Event, Handled};
use crate::flex_axis::event_point;
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::widget::{EventCx, LayoutCx, Widget};

/// `DialogKind` selects between standard modal dialogs and blocking alert dialogs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DialogKind {
    /// This kind publishes [`crate::Role::Dialog`].
    #[default]
    Standard,
    /// This kind publishes [`crate::Role::AlertDialog`] and paints a warning triangle.
    Alert,
}

/// `Dialog` wraps a `background` widget and an optional modal overlay sheet without locking the
/// window or sharing identifiers with child widgets.
pub struct Dialog {
    id: NodeId,
    background: Box<dyn Widget>,
    sheet: DialogSheet,
    size: Size,
}

impl Dialog {
    /// `new` creates a closed modal host over `background` with modal `content`.
    pub fn new(background: impl Widget + 'static, content: impl Widget + 'static) -> Dialog {
        Dialog {
            id: NodeId::next(),
            background: Box::new(background),
            sheet: DialogSheet::new(Box::new(content)),
            size: Size::ZERO,
        }
    }

    /// `with_id` assigns an explicit [`NodeId`] to this outer dialog host.
    pub fn with_id(mut self, id: NodeId) -> Dialog {
        self.id = id;
        self
    }

    /// `sheet_id` assigns an explicit [`NodeId`] to the inner modal sheet node.
    pub fn sheet_id(mut self, id: NodeId) -> Dialog {
        self.sheet.id = id;
        self
    }

    /// `heading_id` assigns an explicit [`NodeId`] to the dialog's heading node.
    pub fn heading_id(mut self, id: NodeId) -> Dialog {
        self.sheet.heading_id = id;
        self
    }

    /// `kind` selects [`DialogKind::Standard`] or [`DialogKind::Alert`].
    pub fn kind(mut self, kind: DialogKind) -> Dialog {
        self.sheet.kind = kind;
        self
    }

    /// `title` sets the dialog title shown in the heading and modal accessible name.
    pub fn title(mut self, title: impl Into<String>) -> Dialog {
        self.sheet.title = title.into();
        self
    }

    /// `description` sets the dialog description linked through `described_by`.
    pub fn description(mut self, description: impl Into<String>) -> Dialog {
        self.sheet.description = description.into();
        self
    }

    /// `focus_heading_first` makes the heading focusable and lands initial focus on it when open.
    pub fn focus_heading_first(mut self, enabled: bool) -> Dialog {
        self.sheet.focus_heading_first = enabled;
        self
    }

    /// `open_from` opens the modal dialog remembering `opener` and returns the initial focus target.
    pub fn open_from(&mut self, opener: Option<NodeId>) -> NodeId {
        self.sheet.open_from(opener)
    }

    /// `close` closes the modal dialog and returns the remembered `opener`, if any.
    pub fn close(&mut self) -> Option<NodeId> {
        self.sheet.close()
    }

    /// `is_open` reports whether the modal sheet is currently open.
    pub const fn is_open(&self) -> bool {
        self.sheet.open
    }

    /// `opener` returns the remembered opener [`NodeId`], if any.
    pub const fn opener(&self) -> Option<NodeId> {
        self.sheet.opener
    }

    /// `scroll_offset` returns the dialog body's current vertical scroll offset in logical points.
    pub fn scroll_offset(&self) -> f32 {
        self.sheet.scroll_offset()
    }

    /// `max_scroll` returns the maximum vertical scroll offset of the open dialog card.
    pub fn max_scroll(&self) -> f32 {
        self.sheet.max_scroll()
    }

    /// `on_cancel` registers the handler invoked when `Escape` or `A11yAction::Cancel` closes the
    /// dialog.
    pub fn on_cancel(mut self, handler: impl FnMut(&dyn Widget, &mut EventCx) + 'static) -> Dialog {
        self.sheet.on_cancel = Some(Box::new(handler));
        self
    }

    /// `background` returns a shared reference to the wrapped background widget.
    pub fn background(&self) -> &dyn Widget {
        self.background.as_ref()
    }

    /// `background_mut` returns a mutable reference to the wrapped background widget.
    pub fn background_mut(&mut self) -> &mut dyn Widget {
        self.background.as_mut()
    }

    /// `content` returns a shared reference to the modal body widget.
    pub fn content(&self) -> &dyn Widget {
        self.sheet.content.as_ref()
    }

    /// `content_mut` returns a mutable reference to the modal body widget.
    pub fn content_mut(&mut self) -> &mut dyn Widget {
        self.sheet.content.as_mut()
    }

    /// `set_content` replaces the modal body widget and resets the scroll offset.
    pub fn set_content(&mut self, content: impl Widget + 'static) {
        self.sheet.content = Box::new(content);
        self.sheet.scroll_y = 0.0;
        if self.sheet.open {
            self.sheet.overlay.renew_generation();
            self.sheet.needs_initial_focus = true;
        }
    }

    pub(crate) fn ensure_focused_visible(
        &mut self,
        snap: &crate::access::A11ySnapshot,
        id_map: &crate::access::NodeIdMap,
        focused: NodeId,
        reveal: Reveal,
    ) -> bool {
        self.sheet
            .ensure_focused_visible(snap, id_map, focused, reveal)
    }

    pub(crate) fn overlay(
        &mut self,
    ) -> (
        NodeId,
        &mut crate::app_overlay::OverlayState,
        Option<crate::app_focus::RestoreTarget>,
    ) {
        let target = self.sheet.opener.map(crate::app_focus::RestoreTarget::Node);
        (self.sheet.id, &mut self.sheet.overlay, target)
    }

    pub(crate) fn heading(&self) -> NodeId {
        self.sheet.heading_id
    }

    #[cfg(test)]
    pub(crate) fn needs_initial_focus(&self) -> bool {
        self.sheet.needs_initial_focus
    }

    pub(crate) fn consume_initial_focus(&mut self) {
        self.sheet.needs_initial_focus = false;
    }

    pub(crate) fn resolve_initial_focus(
        &self,
        snap: &crate::access::A11ySnapshot,
        id_map: &crate::access::NodeIdMap,
        order: &[NodeId],
    ) -> Option<NodeId> {
        self.sheet.resolve_initial_focus(snap, id_map, order)
    }

    /// `set_header` updates the dialog kind, title, description and initial-focus policy.
    pub fn set_header(
        &mut self,
        kind: DialogKind,
        title: impl Into<String>,
        description: impl Into<String>,
        focus_heading_first: bool,
    ) {
        self.sheet.kind = kind;
        self.sheet.title = title.into();
        self.sheet.description = description.into();
        self.sheet.focus_heading_first = focus_heading_first;
    }
}

impl Widget for Dialog {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        let clamped = Size::new(non_neg(max.w), non_neg(max.h));
        let _ = self.background.layout(cx, clamped);
        let _ = self.sheet.layout(cx, clamped);
        self.size = clamped;
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        cx.paint_child(bounds, self.background.as_ref());
        if self.sheet.open {
            cx.paint_child(bounds, &self.sheet);
        }
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) {
            return Handled::No;
        }
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        if self.sheet.open {
            if event_point(ev).is_some() {
                let _ = cx.dispatch_child(bounds, &mut self.sheet, ev);
                return Handled::Yes;
            }
            return Handled::No;
        }
        if event_point(ev).is_some() {
            return cx.dispatch_child(bounds, self.background.as_mut(), ev);
        }
        Handled::No
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let _ = builder.build_child(self.background.as_ref());
        let _ = builder.build_child(&self.sheet);
        None
    }

    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }

    fn children(&self) -> Vec<&dyn Widget> {
        vec![self.background.as_ref(), &self.sheet]
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![self.background.as_mut(), &mut self.sheet]
    }
}
