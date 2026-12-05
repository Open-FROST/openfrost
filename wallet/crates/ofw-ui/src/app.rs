//! This module holds [`App`], the headless retained-mode core driving layout, focus, events,
//! rendering and accessibility snapshots.

use ofw_font::GlyphCache;
use ofw_raster::Canvas;

use crate::access::{
    A11yAction, A11yEvent, A11yKey, A11yResult, A11ySnapshot, A11yValue, NodeId, NodeIdMap,
};
use crate::access_diff::diff_snapshots;
use crate::app_a11y::{
    apply_focus_to_snapshot, build_raw_snapshot, check_a11y_gate, drop_secure_text_events,
    resolve_a11y_focus_target,
};
use crate::app_dispatch::{
    drain_widget_queues, push_redraw, reserve_widget_ids, route_event, translate_menu_effects,
};
use crate::event::{AppEffect, Event};
use crate::focus::{collect_focus_order, modal_reach, paint_focus_ring, FocusManager};
use crate::geometry::{Point, Size};
use crate::render::{Fonts, PaintCx};
use crate::theme::{FocusRingStyle, Theme};
use crate::viewport::{allocate_canvas, clamp_viewport, sanitize_scale, DEFAULT_SCALE};
use crate::widget::{EventCx, EventOutcome, LayoutCx, PointerCapture, Widget};

const DEFAULT_WIDTH: f32 = 900.0;
const DEFAULT_HEIGHT: f32 = 600.0;
const INITIAL_REVISION: u64 = 1;
const DEFAULT_TITLE: &str = "OpenFROST Wallet";

/// `Change` carries what one event or update hands to the next published snapshot.
#[derive(Default)]
struct Change {
    explicit: Vec<A11yEvent>,
    focus_request: Option<Option<NodeId>>,
    ime_commit: bool,
}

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
        reserve_widget_ids(root.as_ref(), &mut id_map);
        let size = Size::new(DEFAULT_WIDTH, DEFAULT_HEIGHT);
        let fonts = Fonts::bundled();
        let mut layout_cx = LayoutCx::new(&theme, &fonts, DEFAULT_SCALE);
        let _ = root.layout(&mut layout_cx, size);
        let mut snapshot = build_raw_snapshot(
            root.as_ref(),
            &mut id_map,
            DEFAULT_TITLE,
            size,
            INITIAL_REVISION,
        );
        let mut focus = FocusManager::new();
        let order = collect_focus_order(root.as_ref(), Some(&snapshot), &id_map);
        let _ = focus.reconcile(&order);
        apply_focus_to_snapshot(&mut snapshot, focus.current());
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
        let focused_live = self.focus.current();
        let focused_raw = focused_live.map(|id| self.id_map.raw_widget_id(id));
        let modal = modal_reach(self.root.as_ref(), &self.snapshot, &self.id_map);
        let mut cx = EventCx::new(
            &self.theme,
            &self.fonts,
            &mut self.id_map,
            focused_live,
            focused_raw,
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
        let mut widget_focus = None;
        drain_widget_queues(
            self.root.as_mut(),
            &mut out.effects,
            &mut out.a11y_events,
            &mut widget_focus,
        );
        self.apply_post_event(&ev, &out);
        let change = Change {
            explicit: out.a11y_events,
            focus_request: out.focus_request.or(widget_focus),
            ime_commit: matches!(ev, Event::ImeCommit(_)),
        };
        if self.publish(change) {
            push_redraw(&mut out.effects);
        }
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

    /// `take_a11y_events` drains pending accessibility events after bridge delivery. The bridge
    /// drains every frame, even with no screen reader running, because events accumulate until
    /// it does.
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
        if result == A11yResult::Unsupported && action != A11yAction::Focus {
            return (result, Vec::new());
        }
        // A rejecting widget may still change state, such as marking itself invalid, so every
        // answer except Unsupported publishes.
        self.finish_a11y_action(id, action, result, origin)
    }

    /// `focus` returns the currently focused [`NodeId`], if any.
    pub fn focus(&self) -> Option<NodeId> {
        self.focus.current()
    }

    /// `set_focus` moves focus to `target` when valid, returning true when focus changed.
    pub fn set_focus(&mut self, target: Option<NodeId>) -> bool {
        let resolved = target.map(|id| self.id_map.resolve_live(id));
        let order = collect_focus_order(self.root.as_ref(), Some(&self.snapshot), &self.id_map);
        let changed = self.focus.set(resolved, &order);
        if changed {
            self.publish_a11y(Vec::new());
        }
        changed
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

    fn sync_tree(&mut self) -> Vec<AppEffect> {
        reserve_widget_ids(self.root.as_ref(), &mut self.id_map);
        let mut effects = Vec::new();
        let mut a11y_events = Vec::new();
        let mut focus_request = None;
        drain_widget_queues(
            self.root.as_mut(),
            &mut effects,
            &mut a11y_events,
            &mut focus_request,
        );
        self.layout_tree();
        let _ = self.publish(Change {
            explicit: a11y_events,
            focus_request,
            ..Change::default()
        });
        push_redraw(&mut effects);
        effects
    }

    fn apply_post_event(&mut self, ev: &Event, out: &EventOutcome) {
        if let Some(capture) = out.pointer_capture {
            self.pointer_capture = capture;
        }
        if matches!(ev, Event::MouseUp { .. }) && out.pointer_capture.is_none() {
            self.pointer_capture = None;
        }
        if out.needs_layout {
            self.layout_tree();
        }
    }

    fn layout_tree(&mut self) {
        let mut cx = LayoutCx::new(&self.theme, &self.fonts, self.scale);
        let _ = self.root.layout(&mut cx, self.size);
    }

    fn finish_a11y_action(
        &mut self,
        id: NodeId,
        action: A11yAction,
        result: A11yResult,
        origin: Point,
    ) -> (A11yResult, Vec<AppEffect>) {
        let mut effects = Vec::new();
        let mut a11y_events = Vec::new();
        let mut focus_request = None;
        drain_widget_queues(
            self.root.as_mut(),
            &mut effects,
            &mut a11y_events,
            &mut focus_request,
        );
        translate_menu_effects(&mut effects, origin);
        self.layout_tree();
        let next_rev = self.snapshot.revision.saturating_add(1);
        let next = self.build_raw_next(next_rev);
        let order = collect_focus_order(self.root.as_ref(), Some(&next), &self.id_map);
        let mut outcome = result;
        if action == A11yAction::Focus && result != A11yResult::Rejected {
            let resolved_req = focus_request.map(|t| t.map(|x| self.id_map.resolve_live(x)));
            match resolve_a11y_focus_target(id, result, resolved_req, &next, &order) {
                Some(target) => {
                    focus_request = Some(target);
                    outcome = A11yResult::Handled;
                }
                None => outcome = A11yResult::Rejected,
            }
        }
        let change = Change {
            explicit: a11y_events,
            focus_request,
            ..Change::default()
        };
        let _ = self.apply_focus_and_publish(next, &order, change);
        push_redraw(&mut effects);
        (outcome, effects)
    }

    fn build_raw_next(&mut self, revision: u64) -> A11ySnapshot {
        build_raw_snapshot(
            self.root.as_ref(),
            &mut self.id_map,
            &self.title,
            self.size,
            revision,
        )
    }

    fn publish_a11y(&mut self, explicit: Vec<A11yEvent>) {
        let _ = self.publish(Change {
            explicit,
            ..Change::default()
        });
    }

    /// `publish` builds the next snapshot and publishes it when anything semantic changed,
    /// returning true when focus moved.
    fn publish(&mut self, change: Change) -> bool {
        let next_rev = self.snapshot.revision.saturating_add(1);
        let next = self.build_raw_next(next_rev);
        let order = collect_focus_order(self.root.as_ref(), Some(&next), &self.id_map);
        self.apply_focus_and_publish(next, &order, change)
    }

    fn apply_focus_and_publish(
        &mut self,
        mut next: A11ySnapshot,
        order: &[NodeId],
        change: Change,
    ) -> bool {
        let Change {
            mut explicit,
            focus_request,
            ime_commit,
        } = change;
        explicit.retain(|ev| !ev.core_derived());
        for ev in &mut explicit {
            ev.remap_ids(|id| self.id_map.resolve_live(id));
        }
        drop_secure_text_events(&mut explicit, [&self.snapshot, &next]);
        let resolved_req = focus_request.map(|t| t.map(|id| self.id_map.resolve_live(id)));
        let mut focus_changed = resolved_req.is_some_and(|target| self.focus.set(target, order));
        if self.focus.reconcile(order) {
            focus_changed = true;
        }
        apply_focus_to_snapshot(&mut next, self.focus.current());
        let diff = diff_snapshots(&self.snapshot, &next, explicit, ime_commit);
        if !diff.changed {
            return focus_changed;
        }
        for id in diff.destroyed {
            self.id_map.retire(id);
        }
        let mut pending = std::mem::take(&mut self.snapshot.events);
        pending.extend(diff.events);
        next.events = pending;
        self.snapshot = next;
        focus_changed
    }
}
