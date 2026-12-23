//! This module implements the internal modal sheet child widget of [`super::Dialog`].

use std::cell::Cell;

use super::scroll::first_focus_stop;
use super::sheet_nav::FocusSeen;
use super::DialogKind;
use crate::access::{A11yAction, A11yBuilder, A11yEvent, A11yResult, A11yValue, NodeId};
use crate::event::{AppEffect, Event, Handled};
use crate::flex_axis::event_point;
use crate::geometry::{Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::Theme;
use crate::widget::{subtree_ids, EventCx, LayoutCx, Widget};

pub(super) type CancelHandler = Box<dyn FnMut(&dyn Widget, &mut EventCx)>;

#[derive(Default)]
pub(super) struct SheetGeom {
    pub(super) size: Size,
    pub(super) card_rect: Rect,
    pub(super) viewport_rect: Rect,
    pub(super) heading_local: Rect,
    pub(super) desc_local: Rect,
    pub(super) content_y: f32,
    pub(super) content_size: Size,
    pub(super) scroll_content_h: f32,
    pub(super) focus_gutter: f32,
}

pub(super) struct DialogSheet {
    pub(super) id: NodeId,
    pub(super) heading_id: NodeId,
    pub(super) kind: DialogKind,
    pub(super) title: String,
    pub(super) description: String,
    pub(super) focus_heading_first: bool,
    pub(super) open: bool,
    pub(super) opener: Option<NodeId>,
    pub(super) laid_out: bool,
    pub(super) needs_initial_focus: bool,
    pub(super) heading_focusable: Cell<bool>,
    pub(super) content: Box<dyn Widget>,
    pub(super) geom: SheetGeom,
    pub(super) scroll_y: f32,
    pub(super) window_origin: Cell<Point>,
    pub(super) title_lines: Vec<String>,
    pub(super) desc_lines: Vec<String>,
    pub(super) last_theme: Theme,
    pub(super) on_cancel: Option<CancelHandler>,
    pub(super) pending_effects: Vec<AppEffect>,
    pub(super) pending_a11y: Vec<A11yEvent>,
    pub(super) pending_focus: Option<Option<NodeId>>,
    pub(super) focus_seen: Option<FocusSeen>,
}

impl DialogSheet {
    pub(super) fn new(content: Box<dyn Widget>) -> DialogSheet {
        DialogSheet {
            id: NodeId::next(),
            heading_id: NodeId::next(),
            kind: DialogKind::Standard,
            title: "Dialog".to_string(),
            description: String::new(),
            focus_heading_first: false,
            open: false,
            opener: None,
            laid_out: false,
            needs_initial_focus: false,
            heading_focusable: Cell::new(false),
            content,
            geom: SheetGeom::default(),
            scroll_y: 0.0,
            window_origin: Cell::new(Point::ZERO),
            title_lines: Vec::new(),
            desc_lines: Vec::new(),
            last_theme: Theme::light(),
            on_cancel: None,
            pending_effects: Vec::new(),
            pending_a11y: Vec::new(),
            pending_focus: None,
            focus_seen: None,
        }
    }

    /// `open_from` opens the sheet. Opening supersedes the focus return that a close queued in
    /// the same turn, so the sheet's initial focus applies.
    pub(super) fn open_from(&mut self, opener: Option<NodeId>) -> NodeId {
        if !self.open {
            self.opener = opener;
            self.pending_focus = None;
            self.focus_seen = None;
        }
        self.open = true;
        self.scroll_y = 0.0;
        self.needs_initial_focus = true;
        self.initial_focus_target()
    }

    pub(super) fn clear_open_geom(&mut self) {
        self.open = false;
        self.needs_initial_focus = false;
        self.scroll_y = 0.0;
        self.geom.card_rect = Rect::ZERO;
        self.geom.viewport_rect = Rect::ZERO;
        self.geom.scroll_content_h = 0.0;
    }

    pub(super) fn close(&mut self) -> Option<NodeId> {
        if !self.open {
            return None;
        }
        self.clear_open_geom();
        let opener = self.opener.take();
        if self.laid_out {
            self.pending_focus = Some(opener);
        }
        opener
    }

    pub(super) fn scroll_offset(&self) -> f32 {
        self.scroll_y
    }

    pub(super) fn max_scroll(&self) -> f32 {
        (self.geom.scroll_content_h - self.geom.viewport_rect.h).max(0.0)
    }

    pub(super) fn scroll_origin(&self) -> Point {
        Point::new(
            self.geom.viewport_rect.x,
            self.geom.viewport_rect.y - self.scroll_y,
        )
    }

    pub(super) fn content_origin(&self) -> Point {
        Point::new(
            self.geom.viewport_rect.x + self.geom.focus_gutter,
            self.geom.viewport_rect.y + self.geom.content_y - self.scroll_y,
        )
    }

    pub(super) fn initial_focus_target(&self) -> NodeId {
        if self.focus_heading_first {
            return self.heading_id;
        }
        first_focus_stop(self.content.as_ref()).unwrap_or(self.heading_id)
    }
}

impl Widget for DialogSheet {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.layout_sheet(cx, max)
    }

    fn paint(&self, cx: &mut PaintCx) {
        self.paint_sheet(cx);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) || !self.open {
            return Handled::No;
        }
        match *ev {
            Event::Key {
                key,
                mods,
                down: true,
            } => self.handle_key(cx, key, mods),
            Event::Key { down: false, .. } | Event::MenuCommand(_) => Handled::Yes,
            Event::Text(_)
            | Event::Paste(_)
            | Event::ImePreedit { .. }
            | Event::ImeCommit(_)
            | Event::ImeUnmark
            | Event::ImePreeditRange { .. }
            | Event::ImeReplace { .. } => Handled::No,
            Event::Scroll { dy, at, .. } => self.handle_scroll(cx, ev, dy, at),
            _ => self.handle_pointer(cx, ev),
        }
    }

    fn focus_stops(&self) -> Vec<NodeId> {
        if self.open {
            vec![self.heading_id]
        } else {
            Vec::new()
        }
    }

    /// A closed dialog keeps its heading and content, which publish once it opens. Their ids stay
    /// reserved meanwhile, so no other node takes one of them first.
    fn published_ids(&self) -> Vec<NodeId> {
        let mut ids = vec![self.heading_id];
        if !self.open {
            subtree_ids(self.content.as_ref(), &mut ids);
        }
        ids
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        self.build_sheet_a11y(builder)
    }

    fn perform_a11y(&mut self, id: NodeId, action: A11yAction, _: Option<A11yValue>) -> A11yResult {
        if !self.open {
            return A11yResult::Unsupported;
        }
        if id == self.heading_id && action == A11yAction::Focus && self.heading_focusable.get() {
            self.scroll_y = 0.0;
            return A11yResult::Handled;
        }
        if id == self.id && action == A11yAction::Cancel {
            self.cancel_from_a11y();
            return A11yResult::Handled;
        }
        A11yResult::Unsupported
    }

    fn children(&self) -> Vec<&dyn Widget> {
        if self.open {
            vec![self.content.as_ref()]
        } else {
            Vec::new()
        }
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        if self.open {
            vec![self.content.as_mut()]
        } else {
            Vec::new()
        }
    }

    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.pending_effects)
    }

    fn take_a11y_events(&mut self) -> Vec<A11yEvent> {
        std::mem::take(&mut self.pending_a11y)
    }

    fn take_focus_request(&mut self) -> Option<Option<NodeId>> {
        self.pending_focus.take()
    }
}

impl DialogSheet {
    fn handle_pointer(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let Some(at) = event_point(ev) else {
            return Handled::No;
        };
        if self.geom.viewport_rect.contains(at) {
            let rect = Rect::from_origin_size(self.content_origin(), self.geom.content_size);
            let _ = cx.dispatch_child(rect, self.content.as_mut(), ev);
        }
        Handled::Yes
    }
}
