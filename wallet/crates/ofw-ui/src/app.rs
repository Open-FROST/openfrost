//! This module holds [`App`], the headless retained-mode core driving layout, focus, events,
//! rendering and accessibility snapshots.

use ofw_font::GlyphCache;
use ofw_raster::Canvas;

use crate::access::{
    A11yAction, A11yEvent, A11yResult, A11ySnapshot, A11yValue, NodeId, NodeIdMap,
};
use crate::access_diff::diff_snapshots;
use crate::app_a11y::{apply_focus_to_snapshot, build_raw_snapshot, check_a11y_gate};
use crate::app_dispatch::{
    allocate_canvas, drain_widget_queues, push_redraw, reserve_widget_ids, route_event,
    sanitize_scale, DEFAULT_SCALE,
};
use crate::event::{AppEffect, Event};
use crate::focus::{collect_focus_order, paint_focus_ring, FocusManager};
use crate::geometry::{non_neg, Size};
use crate::render::{Fonts, PaintCx};
use crate::theme::{FocusRingStyle, Theme};
use crate::widget::{EventCx, EventOutcome, LayoutCx, Widget};

const DEFAULT_WIDTH: f32 = 900.0;
const DEFAULT_HEIGHT: f32 = 600.0;
const INITIAL_REVISION: u64 = 1;
const DEFAULT_TITLE: &str = "OpenFROST Wallet";

/// `App` owns the root widget tree, layout state, focus state, pixel buffer and accessibility
/// snapshot.
pub struct App {
    root: Box<dyn Widget>,
    theme: Theme,
    title: String,
    fonts: Fonts,
    glyphs: GlyphCache,
    canvas: Canvas,
    size: Size,
    scale: f32,
    focus: FocusManager,
    id_map: NodeIdMap,
    snapshot: A11ySnapshot,
    pointer_capture: Option<NodeId>,
}

impl App {
    /// `new` builds an application around `root` and `theme`, running initial layout and building
    /// the first accessibility snapshot.
    pub fn new(root: Box<dyn Widget>, theme: Theme) -> App {
        App::with_id_map(root, theme, NodeIdMap::new())
    }

    /// `with_id_map` builds an application reusing pre-allocated persistent identifiers in
    /// `id_map`.
    pub fn with_id_map(root: Box<dyn Widget>, theme: Theme, mut id_map: NodeIdMap) -> App {
        reserve_widget_ids(root.as_ref(), &mut id_map);
        let size = Size::new(DEFAULT_WIDTH, DEFAULT_HEIGHT);
        let snapshot = build_raw_snapshot(
            root.as_ref(),
            &mut id_map,
            DEFAULT_TITLE,
            size,
            INITIAL_REVISION,
        );
        let mut app = App {
            root,
            theme,
            title: DEFAULT_TITLE.to_string(),
            fonts: Fonts::bundled(),
            glyphs: GlyphCache::new(),
            canvas: allocate_canvas(size, DEFAULT_SCALE),
            size,
            scale: DEFAULT_SCALE,
            focus: FocusManager::new(),
            id_map,
            snapshot,
            pointer_capture: None,
        };
        app.layout_tree();
        app.snapshot = app.build_current_snapshot(INITIAL_REVISION);
        app
    }

    /// `with_title` sets the root window accessible name and refreshes the snapshot.
    pub fn with_title(mut self, title: impl Into<String>) -> App {
        self.title = title.into();
        self.snapshot = self.build_current_snapshot(self.snapshot.revision);
        self
    }

    /// `resize` updates the logical viewport `size` and display `scale`, re-laying out the tree.
    pub fn resize(&mut self, size: Size, scale: f32) {
        self.size = Size::new(non_neg(size.w), non_neg(size.h));
        self.scale = sanitize_scale(scale);
        self.canvas = allocate_canvas(self.size, self.scale);
        self.layout_tree();
        self.publish_a11y(Vec::new());
    }

    /// `handle` routes one input event through focus and widgets, returning platform effects.
    pub fn handle(&mut self, ev: Event) -> Vec<AppEffect> {
        let mut cx = EventCx::new(&self.theme, &self.fonts, self.focus.current());
        route_event(
            self.root.as_mut(),
            &mut self.focus,
            &self.snapshot,
            self.pointer_capture,
            &mut cx,
            &ev,
        );
        let mut out = cx.into_outcome();
        drain_widget_queues(self.root.as_mut(), &mut out.effects, &mut out.a11y_events);
        self.apply_post_event(&ev, &mut out);
        self.publish_a11y(out.a11y_events);
        out.effects
    }

    /// `render` paints the retained widget tree and active focus ring into the pixel buffer.
    pub fn render(&mut self) -> &Canvas {
        self.canvas.clear(self.theme.surface);
        let focus_ring = {
            let mut cx = PaintCx::new(
                &mut self.canvas,
                &self.theme,
                &self.fonts,
                &mut self.glyphs,
                self.scale,
                self.focus.current(),
            );
            self.root.paint(&mut cx);
            cx.focus_ring()
        };
        let fallback = self
            .focus
            .current()
            .and_then(|id| self.snapshot.node(id))
            .map(|node| (node.bounds, FocusRingStyle::Default));
        if let Some((rect, style)) = focus_ring.or(fallback) {
            paint_focus_ring(&mut self.canvas, rect, self.scale, &self.theme, style);
        }
        &self.canvas
    }

    /// `a11y_snapshot` returns the latest immutably published accessibility tree snapshot.
    pub fn a11y_snapshot(&self) -> A11ySnapshot {
        self.snapshot.clone()
    }

    /// `perform_a11y` dispatches an accessibility action through the widget command path.
    pub fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        value: Option<A11yValue>,
    ) -> (A11yResult, Vec<AppEffect>) {
        if let Some(blocked) = check_a11y_gate(&self.snapshot, id, &action) {
            return (blocked, Vec::new());
        }
        let mut result = self.root.perform_a11y(id, action.clone(), value);
        if action == A11yAction::Focus {
            result = self.apply_a11y_focus(id, result);
        }
        if result != A11yResult::Handled {
            return (result, Vec::new());
        }
        let mut effects = Vec::new();
        let mut a11y_events = Vec::new();
        drain_widget_queues(self.root.as_mut(), &mut effects, &mut a11y_events);
        self.layout_tree();
        self.publish_a11y(a11y_events);
        push_redraw(&mut effects);
        (A11yResult::Handled, effects)
    }

    /// `focus` returns the currently focused [`NodeId`], if any.
    pub fn focus(&self) -> Option<NodeId> {
        self.focus.current()
    }

    /// `set_focus` moves focus to `target` when valid, returning true when focus changed.
    pub fn set_focus(&mut self, target: Option<NodeId>) -> bool {
        let order = collect_focus_order(self.root.as_ref(), Some(&self.snapshot));
        let changed = self.focus.set(target, &order);
        if changed {
            self.publish_a11y(Vec::new());
        }
        changed
    }

    /// `release_destroyed_a11y` notifies the identifier map that the bridge released `ids`.
    pub fn release_destroyed_a11y(&mut self, ids: &[NodeId]) {
        for &id in ids {
            self.id_map.release(id);
        }
    }

    /// `size` returns the current logical viewport size.
    pub fn size(&self) -> Size {
        self.size
    }

    /// `scale` returns the current display scale factor.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// `theme` returns the active [`Theme`].
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// `set_theme` replaces the active [`Theme`] and re-lays out the widget tree.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.layout_tree();
        self.publish_a11y(Vec::new());
    }

    /// `root` returns a shared reference to the root widget.
    pub fn root(&self) -> &dyn Widget {
        self.root.as_ref()
    }

    /// `root_mut` returns a mutable reference to the root widget.
    pub fn root_mut(&mut self) -> &mut dyn Widget {
        self.root.as_mut()
    }

    fn apply_post_event(&mut self, ev: &Event, out: &mut EventOutcome) {
        if let Some(capture) = out.pointer_capture {
            self.pointer_capture = capture;
        }
        if matches!(ev, Event::MouseUp { .. }) && out.pointer_capture.is_none() {
            self.pointer_capture = None;
        }
        if let Some(target) = out.focus_request {
            let order = collect_focus_order(self.root.as_ref(), Some(&self.snapshot));
            if self.focus.set(target, &order) {
                push_redraw(&mut out.effects);
            }
        }
        if out.needs_layout {
            self.layout_tree();
        }
    }

    fn layout_tree(&mut self) {
        let mut cx = LayoutCx::new(&self.theme, &self.fonts, self.scale);
        let _ = self.root.layout(&mut cx, self.size);
    }

    fn apply_a11y_focus(&mut self, id: NodeId, widget_result: A11yResult) -> A11yResult {
        if widget_result == A11yResult::Rejected {
            return A11yResult::Rejected;
        }
        let order = collect_focus_order(self.root.as_ref(), Some(&self.snapshot));
        if order.contains(&id) {
            let _ = self.focus.set(Some(id), &order);
            return A11yResult::Handled;
        }
        widget_result
    }

    fn build_current_snapshot(&mut self, revision: u64) -> A11ySnapshot {
        let mut next = build_raw_snapshot(
            self.root.as_ref(),
            &mut self.id_map,
            &self.title,
            self.size,
            revision,
        );
        let order = collect_focus_order(self.root.as_ref(), Some(&next));
        let _ = self.focus.reconcile(&order);
        apply_focus_to_snapshot(&mut next, self.focus.current());
        next
    }

    fn publish_a11y(&mut self, explicit: Vec<A11yEvent>) {
        let next_rev = self.snapshot.revision.saturating_add(1);
        let mut next = self.build_current_snapshot(next_rev);
        let diff = diff_snapshots(&self.snapshot, &next, explicit);
        if !diff.changed {
            return;
        }
        for id in diff.destroyed {
            self.id_map.retire(id);
        }
        next.events = diff.events;
        self.snapshot = next;
    }
}
