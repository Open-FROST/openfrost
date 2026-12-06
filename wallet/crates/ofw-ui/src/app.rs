//! This module holds [`App`], the headless retained-mode core driving layout, focus, events,
//! rendering and accessibility snapshots.

#[path = "app_capture.rs"]
mod capture;
#[path = "app_publish.rs"]
mod publish;

use ofw_font::GlyphCache;
use ofw_raster::Canvas;

use self::publish::{initial_focus_and_snapshot, Change};
use crate::access::{
    A11yAction, A11yEvent, A11yKey, A11yResult, A11ySnapshot, A11yValue, NodeId, NodeIdMap,
};
use crate::app_a11y::check_a11y_gate;
use crate::app_dispatch::{push_redraw, route_event};
use crate::event::{AppEffect, Cursor, Event, MouseButton};
use crate::focus::{collect_focus_order, modal_reach, paint_focus_ring, FocusManager};
use crate::geometry::{Point, Size};
use crate::render::{Fonts, PaintCx};
use crate::theme::{FocusRingStyle, Theme};
use crate::viewport::{allocate_canvas, clamp_viewport, sanitize_scale, DEFAULT_SCALE};
use crate::widget::{EventCx, PointerCapture, Widget};

const DEFAULT_WIDTH: f32 = 900.0;
const DEFAULT_HEIGHT: f32 = 600.0;
pub(super) const INITIAL_REVISION: u64 = 1;
pub(super) const DEFAULT_TITLE: &str = "OpenFROST Wallet";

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
    pointer_capture: Option<PointerCapture>,
    held_buttons: Vec<MouseButton>,
    cursor: Cursor,
    pending_cursor_reset: bool,
}

impl App {
    /// `new` builds an application around `root` and `theme`, running initial layout and building
    /// the first accessibility snapshot.
    pub fn new(root: Box<dyn Widget>, theme: Theme) -> App {
        App::with_id_map(root, theme, NodeIdMap::new())
    }

    /// `with_id_map` builds an application reusing pre-allocated persistent identifiers in
    /// `id_map`.
    pub fn with_id_map(mut root: Box<dyn Widget>, theme: Theme, mut id_map: NodeIdMap) -> App {
        let size = Size::new(DEFAULT_WIDTH, DEFAULT_HEIGHT);
        let fonts = Fonts::bundled();
        let (focus, snapshot) =
            initial_focus_and_snapshot(root.as_mut(), &theme, &fonts, &mut id_map, size);
        App {
            root,
            theme,
            title: DEFAULT_TITLE.to_string(),
            fonts,
            glyphs: GlyphCache::new(),
            canvas: allocate_canvas(size, DEFAULT_SCALE),
            size,
            scale: DEFAULT_SCALE,
            focus,
            id_map,
            snapshot,
            pointer_capture: None,
            held_buttons: Vec::new(),
            cursor: Cursor::Default,
            pending_cursor_reset: false,
        }
    }

    /// `with_title` sets the root window accessible name and publishes the change.
    pub fn with_title(mut self, title: impl Into<String>) -> App {
        self.set_title(title);
        self
    }

    /// `set_title` names the synthetic window root and publishes any semantic change. When the
    /// root widget publishes its own `Window` node, that node's name stands.
    pub fn set_title(&mut self, title: impl Into<String>) {
        self.title = title.into();
        self.publish_a11y(Vec::new());
    }

    /// `resize` updates the logical viewport `size` and display `scale`, re-laying out the tree.
    pub fn resize(&mut self, size: Size, scale: f32) {
        self.scale = sanitize_scale(scale);
        self.size = clamp_viewport(size, self.scale);
        self.canvas = allocate_canvas(self.size, self.scale);
        self.layout_tree();
        self.publish_a11y(Vec::new());
    }

    /// `handle` routes one input event through focus and widgets, returning platform effects.
    pub fn handle(&mut self, ev: Event) -> Vec<AppEffect> {
        let prev_focus = self.focus.current();
        let focused_live = prev_focus;
        let focused_raw = focused_live.map(|id| self.id_map.raw_widget_id(id));
        let active_capture = self.pointer_capture.filter(|c| c.live).map(|c| c.target);
        let modal = modal_reach(self.root.as_ref(), &self.snapshot, &self.id_map);
        let mut cx = EventCx::new(
            &self.theme,
            &self.fonts,
            &mut self.id_map,
            focused_live,
            focused_raw,
            active_capture,
            modal,
        );
        route_event(
            self.root.as_mut(),
            &mut self.focus,
            &self.snapshot,
            self.pointer_capture,
            &mut cx,
            &ev,
        );
        let mut out = cx.into_outcome();
        self.finish_handle_event(&ev, &mut out, prev_focus);
        out.effects
    }

    /// `render` paints the retained widget tree and active focus ring into the pixel buffer.
    pub fn render(&mut self) -> &Canvas {
        self.canvas.clear(self.theme.surface);
        let focused_live = self.focus.current();
        let focused_raw = focused_live.map(|id| self.id_map.raw_widget_id(id));
        let focus_ring = {
            let mut cx = PaintCx::new(
                &mut self.canvas,
                &self.theme,
                &self.fonts,
                &mut self.glyphs,
                self.scale,
                focused_live,
                focused_raw,
            );
            self.root.paint(&mut cx);
            cx.focus_ring()
        };
        let fallback = focused_live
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

    #[cfg(test)]
    pub(crate) fn snapshot_ref(&self) -> &A11ySnapshot {
        &self.snapshot
    }

    /// `take_a11y_events` drains pending accessibility events after bridge delivery. The bridge
    /// drains every frame, even with no screen reader running, because events pile up between
    /// drains.
    pub fn take_a11y_events(&mut self) -> Vec<A11yEvent> {
        std::mem::take(&mut self.snapshot.events)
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
        let origin = self
            .snapshot
            .node(id)
            .map_or(Point::ZERO, |node| node.bounds.origin());
        let raw_id = self.id_map.raw_widget_id(id);
        let result = self.root.perform_a11y(raw_id, action.clone(), value);
        // Whatever the answer, the widget may have changed state or queued work, such as marking
        // itself invalid, so the call always drains and publishes.
        self.finish_a11y_action(id, action, result, origin)
    }

    /// `focus` returns the currently focused [`NodeId`], if any.
    pub fn focus(&self) -> Option<NodeId> {
        self.focus.current()
    }

    /// `set_focus` moves focus to `target` when valid, returning whether focus changed together
    /// with any effects produced by the focus change.
    #[must_use = "the platform applies any effects produced by the focus change"]
    pub fn set_focus(&mut self, target: Option<NodeId>) -> (bool, Vec<AppEffect>) {
        let prev_focus = self.focus.current();
        let resolved = target.map(|id| self.id_map.resolve_live(id));
        let order = collect_focus_order(self.root.as_ref(), Some(&self.snapshot), &self.id_map);
        let changed = self.focus.set(resolved, &order);
        let mut effects = Vec::new();
        if changed {
            let _ = self.publish(Change {
                prev_focus: Some(prev_focus),
                ..Change::default()
            });
            self.flush_cursor_reset(&mut effects);
            push_redraw(&mut effects);
        }
        (changed, effects)
    }

    /// `release_destroyed_a11y` notifies the identifier map that the bridge released `ids`. A
    /// destroyed id stays reserved until this call, so the bridge acknowledges each `Destroyed`
    /// event, even one whose element it never created.
    pub fn release_destroyed_a11y(&mut self, ids: &[NodeId]) {
        for &id in ids {
            self.id_map.release(id);
        }
    }

    /// `id_for_key` returns the persistent [`NodeId`] mapped to `key` in this application's map.
    pub fn id_for_key(&mut self, key: A11yKey) -> NodeId {
        self.id_map.id_for_key(key)
    }

    /// `id_map` returns a shared reference to the persistent [`NodeIdMap`].
    pub fn id_map(&self) -> &NodeIdMap {
        &self.id_map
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

    /// `set_root` replaces the root widget, reserves identifiers, lays out and publishes a
    /// snapshot. It returns the effects the new tree queued, which the platform applies.
    #[must_use = "the platform applies the effects the new tree queued"]
    pub fn set_root(&mut self, root: Box<dyn Widget>) -> Vec<AppEffect> {
        self.root = root;
        // The capturing widget left with the old tree, even if a new widget reuses its id.
        self.drop_live_capture();
        self.sync_tree()
    }

    /// `update_root` mutates the root widget with access to the identifier map, then lays out and
    /// publishes. It returns the effects the tree queued, which the platform applies.
    #[must_use = "the platform applies the effects the tree queued"]
    pub fn update_root(
        &mut self,
        f: impl FnOnce(&mut dyn Widget, &mut NodeIdMap),
    ) -> Vec<AppEffect> {
        f(self.root.as_mut(), &mut self.id_map);
        self.sync_tree()
    }
}
