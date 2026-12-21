//! This module holds [`App`], the headless retained-mode core driving layout, focus, events,
//! rendering and accessibility snapshots.

#[path = "app_activation.rs"]
mod activation;
#[path = "app_capture.rs"]
mod capture;
#[path = "app_menu.rs"]
mod menu;
#[path = "app_publish.rs"]
mod publish;
#[path = "app_state.rs"]
mod state;
#[path = "app_wipe.rs"]
mod wipe;

use std::collections::BTreeSet;

use ofw_font::GlyphCache;
use ofw_raster::Canvas;

use self::publish::initial_focus_and_snapshot;
use crate::access::{
    A11yAction, A11yEvent, A11yResult, A11ySnapshot, A11yValue, NodeId, NodeIdMap,
};
use crate::access_record::Records;
use crate::app_a11y::BuildRecord;
use crate::app_a11y_gate::check_a11y_gate;
use crate::app_dispatch::route_event;
use crate::app_keyboard::dispatch_cancel;
use crate::event::{AppEffect, Cursor, Event, Handled, MouseButton};
use crate::focus::{paint_focus_ring, FocusManager};
use crate::geometry::{Point, Size};
use crate::render::{Fonts, PaintCx, PaintFocus};
use crate::theme::{FocusRingStyle, Theme};
use crate::viewport::{allocate_canvas, clamp_viewport, sanitize_scale, DEFAULT_SCALE};
use crate::widget::{EventCx, EventOutcome, PointerCapture, Widget};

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
    /// This record holds the secure widgets and the publications of the build of `snapshot`. It
    /// goes with `snapshot`, so the clipboard guard, the keyboard gate and accessibility actions
    /// read the same publish.
    build: BuildRecord,
    speech: state::LiveSpeech,
    /// These records come from the last clean publish of the current root tree, so a composition
    /// cancel under a duplicate-id lock still finds its pre-lock owner widget.
    clean_records: Option<Records>,
    retired_secure: BTreeSet<NodeId>,
    pointer_capture: Option<PointerCapture>,
    held_buttons: Vec<MouseButton>,
    held_activation: Option<Vec<crate::Key>>,
    cursor: Cursor,
    pending_cursor_reset: bool,
    /// This flag tells that the host may show another cursor than `cursor`. Only `republish`
    /// sets it, and the next `SetCursor` that reaches the host clears it.
    host_cursor_stale: bool,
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
        let (focus, snapshot, build) =
            initial_focus_and_snapshot(root.as_mut(), &theme, &fonts, &mut id_map, size);
        let clean_records = (!snapshot.locked).then(|| build.records.clone());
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
            clean_records,
            retired_secure: BTreeSet::new(),
            speech: state::LiveSpeech::new(&build.records),
            build,
            pointer_capture: None,
            held_activation: None,
            held_buttons: Vec::new(),
            cursor: Cursor::Default,
            pending_cursor_reset: false,
            host_cursor_stale: false,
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
        self.title = crate::access_escape::a11y_label(&title.into(), DEFAULT_TITLE);
        self.publish_a11y(Vec::new(), false);
    }

    /// `resize` updates the logical viewport `size` and display `scale`, re-laying out the tree.
    pub fn resize(&mut self, size: Size, scale: f32) {
        self.scale = sanitize_scale(scale);
        self.size = clamp_viewport(size, self.scale);
        self.canvas = allocate_canvas(self.size, self.scale);
        self.layout_tree();
        self.publish_a11y(Vec::new(), true);
    }

    /// `handle` routes one input event through focus and widgets, returning platform effects.
    pub fn handle(&mut self, ev: Event) -> Vec<AppEffect> {
        self.handle_event(ev).1
    }

    /// `handle_event` routes one input event and reports whether a widget consumed that event.
    pub fn handle_event(&mut self, mut ev: Event) -> (Handled, Vec<AppEffect>) {
        self.handle_event_mut(&mut ev)
    }

    /// `deliver_to` sends `ev` only to the widget that owns the node `id`, when `id` is present,
    /// enabled, accessible and inside any open modal. That is the widget that declares `id` as a
    /// focus stop, or else the widget that published it. It refuses while the window is locked.
    pub fn deliver_to(&mut self, id: NodeId, mut ev: Event) -> (Handled, Vec<AppEffect>) {
        self.deliver_to_mut(id, &mut ev)
    }

    /// `cancel_composition` ends the composition the input method discarded on the node `owner`.
    /// It sends an empty `Event::ImePreedit` to the widget that owns the node in the published
    /// build. `owner` resolves to its live id first, so a field that returned on a new id since
    /// the composition, or rebuilt under the lock, still gets the cancel. The cancel reaches that
    /// widget behind a modal, on a disabled node and while the window is locked, so no field keeps
    /// stale marked text. It carries no text, and its effects pass the clipboard guard like those
    /// of any event.
    pub fn cancel_composition(&mut self, owner: NodeId) -> Vec<AppEffect> {
        let live = self.id_map.resolve_live(owner);
        let target = self.cancel_owner(live);
        let cancel = Event::ImePreedit {
            text: String::new(),
            caret: 0,
        };
        let prev_focus = self.focus.current();
        let (_, out) = self.dispatch_along(|root, snap, cx| {
            target.and_then(|index| dispatch_cancel(root, index, snap, cx, &cancel))
        });
        self.finish_handle_event(&cancel, out, prev_focus)
    }

    /// `dispatch_along` runs `send` from the root in a fresh event context and gives its outcome.
    fn dispatch_along(
        &mut self,
        send: impl FnOnce(&mut dyn Widget, &A11ySnapshot, &mut EventCx) -> Option<Handled>,
    ) -> (Handled, EventOutcome) {
        let mut cx = EventCx::new(
            &self.theme,
            &self.fonts,
            &mut self.id_map,
            self.focus.current(),
            self.pointer_capture.filter(|c| c.live),
            &self.build,
        );
        let handled = send(self.root.as_mut(), &self.snapshot, &mut cx).unwrap_or(Handled::No);
        (handled, cx.into_outcome())
    }

    /// `dispatch_input` routes `ev` to the widgets. While the window is locked, no event reaches a
    /// widget. The app still handles a window event itself after this call.
    fn dispatch_input(&mut self, ev: &Event) -> (Handled, EventOutcome) {
        if self.repeat_on_button(ev) {
            return (Handled::Yes, EventOutcome::default());
        }
        if self.is_locked() {
            return (Handled::No, EventOutcome::default());
        }
        let mut cx = EventCx::new(
            &self.theme,
            &self.fonts,
            &mut self.id_map,
            self.focus.current(),
            self.pointer_capture.filter(|c| c.live),
            &self.build,
        );
        let handled = route_event(
            self.root.as_mut(),
            &mut self.focus,
            &self.snapshot,
            self.pointer_capture,
            &mut cx,
            ev,
        );
        (handled, cx.into_outcome())
    }

    /// `render` paints the retained widget tree and active focus ring into the pixel buffer.
    pub fn render(&mut self) -> &Canvas {
        self.canvas.clear(self.theme.surface);
        let focused_live = self.focus.current();
        let focus_ring = {
            let mut cx = PaintCx::new(
                &mut self.canvas,
                &self.theme,
                &self.fonts,
                &mut self.glyphs,
                self.scale,
                PaintFocus {
                    focused: focused_live,
                    capture: self.pointer_capture.filter(|c| c.live),
                    id_map: &self.id_map,
                    records: &self.build.records,
                },
            );
            cx.paint_root(self.root.as_ref());
            cx.focus_ring()
        };
        let fallback = focused_live
            .and_then(|id| self.snapshot.node(id))
            .map(|node| (node.bounds, node.clip, FocusRingStyle::Default));
        if let Some((rect, clip, style)) = focus_ring.or(fallback) {
            paint_focus_ring(&mut self.canvas, rect, clip, self.scale, &self.theme, style);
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

    #[cfg(test)]
    pub(crate) fn glyph_cache_debug(&self) -> String {
        format!("{:?}", self.glyphs)
    }

    /// `take_a11y_events` drains pending accessibility events after bridge delivery. The bridge
    /// drains every frame, even with no screen reader running, because events pile up between
    /// drains.
    pub fn take_a11y_events(&mut self) -> Vec<A11yEvent> {
        std::mem::take(&mut self.snapshot.events)
    }

    /// `perform_a11y` hands an accessibility action to the widget that published the node `id`.
    /// It refuses while the window is locked.
    pub fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        value: Option<A11yValue>,
    ) -> (A11yResult, Vec<AppEffect>) {
        if self.is_locked() {
            return (A11yResult::Unsupported, Vec::new());
        }
        if let Some(blocked) = check_a11y_gate(&self.snapshot, id, &action) {
            return (blocked, Vec::new());
        }
        // The first published node may be an inset panel inside the widget.
        let records = &self.build.records;
        let origin = records
            .publisher(id)
            .and_then(|index| records.get(index))
            .map_or(Point::ZERO, |record| record.origin);
        let result = self.run_a11y_action(id, origin, action.clone(), value);
        // Whatever the answer, the widget may have changed state or queued work, such as marking
        // itself invalid, so the call always drains and publishes.
        self.finish_a11y_action(id, action, result, origin)
    }
}
