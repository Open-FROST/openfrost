//! This module defines [`EventCx`] and the [`EventOutcome`] it hands back to [`crate::App`].

use crate::access::{A11yEvent, A11yKey, Announcement, NodeId, NodeIdMap};
use crate::access_record::Records;
use crate::app_a11y::BuildRecord;
use crate::app_secure::TaggedEffect;
use crate::event::{AppEffect, Cursor, MenuSpec};
use crate::geometry::Point;
use crate::pointer_capture::PointerCapture;
use crate::render::Fonts;
use crate::theme::Theme;

#[path = "event_cx_enter.rs"]
mod enter;

pub(crate) use self::enter::Entry;

#[derive(Default)]
pub(crate) struct EventOutcome {
    pub(crate) effects: Vec<TaggedEffect>,
    pub(crate) a11y_events: Vec<A11yEvent>,
    pub(crate) focus_request: Option<Option<NodeId>>,
    pub(crate) pointer_capture: Option<Option<PointerCapture>>,
    pub(crate) needs_layout: bool,
}

/// `EventCx` collects side effects, focus requests and accessibility events during input handling.
/// It knows the widget it runs for by that widget's record in the published build.
pub struct EventCx<'a> {
    theme: &'a Theme,
    fonts: &'a Fonts,
    id_map: &'a mut NodeIdMap,
    origin: Point,
    focused: Option<NodeId>,
    active_capture: Option<PointerCapture>,
    build: &'a BuildRecord,
    /// This stack holds each widget entered, from the root to the one that runs now.
    entered: Vec<Entry>,
    effects: Vec<TaggedEffect>,
    a11y_events: Vec<A11yEvent>,
    focus_request: Option<Option<NodeId>>,
    pointer_capture: Option<Option<PointerCapture>>,
    needs_layout: bool,
}

impl<'a> EventCx<'a> {
    /// `new` builds the context for one event. `build` is the record of the published snapshot's
    /// build, and `active_capture` the live pointer capture.
    pub(crate) fn new(
        theme: &'a Theme,
        fonts: &'a Fonts,
        id_map: &'a mut NodeIdMap,
        focused: Option<NodeId>,
        active_capture: Option<PointerCapture>,
        build: &'a BuildRecord,
    ) -> EventCx<'a> {
        EventCx {
            theme,
            fonts,
            id_map,
            origin: Point::ZERO,
            focused,
            active_capture,
            build,
            entered: Vec::new(),
            effects: Vec::new(),
            a11y_events: Vec::new(),
            focus_request: None,
            pointer_capture: None,
            needs_layout: false,
        }
    }

    /// `theme` returns the active [`Theme`].
    pub fn theme(&self) -> &Theme {
        self.theme
    }

    /// `fonts` returns the bundled font faces.
    pub fn fonts(&self) -> &Fonts {
        self.fonts
    }

    /// `id_for_key` returns the persistent [`NodeId`] mapped to `key` in the application's map.
    pub fn id_for_key(&mut self, key: A11yKey) -> NodeId {
        self.id_map.id_for_key(key)
    }

    /// `origin` returns the current widget origin in logical window coordinates.
    pub fn origin(&self) -> Point {
        self.origin
    }

    /// `is_focused` reports whether `id` holds keyboard focus. Any id of the focused node's key
    /// counts, because it resolves to the node's live id. The focused node's keys must go to the
    /// widget that asks, or to a widget below it, so a widget whose id names another widget's
    /// node never holds that node's focus.
    pub fn is_focused(&self, id: NodeId) -> bool {
        let Some(focused) = self.focused.filter(|&f| f == self.id_map.resolve_live(id)) else {
            return false;
        };
        let owner = self.records().owner(focused);
        let current = self.entered.last().map(|now| now.record);
        current
            .zip(owner)
            .is_some_and(|(current, owner)| self.records().holds(current, owner))
    }

    /// `has_pointer_capture` reports whether the widget that asks holds the pointer capture under
    /// `id`. The ids match when they resolve to one live id.
    pub fn has_pointer_capture(&self, id: NodeId) -> bool {
        let live = |id: NodeId| self.id_map.resolve_live(id);
        let capture = match self.pointer_capture {
            Some(capture) => capture.filter(|c| c.live),
            None => self.active_capture,
        };
        capture.is_some_and(|c| Some(c.holder) == self.runs_now() && live(c.target) == live(id))
    }

    /// `records` gives the records of the published snapshot's build.
    pub(crate) fn records(&self) -> &'a Records {
        &self.build.records
    }

    /// `focus_order` lists the focus stops of `snapshot`, which the published build produced.
    pub(crate) fn focus_order(&self, snapshot: &crate::access::A11ySnapshot) -> Vec<NodeId> {
        self.build.focus_order(snapshot)
    }

    /// `takes_keys` reports whether keyboard input may reach the widget `index` names.
    pub(crate) fn takes_keys(&self, index: usize) -> bool {
        self.build.reach.takes_keys(index)
    }

    /// `routes_pointer` reports whether pointer input may reach the widget `index` names.
    pub(crate) fn routes_pointer(&self, index: usize) -> bool {
        self.build.reach.routes_pointer(index)
    }

    /// `runs_now` gives the raw id of the widget that runs now.
    fn runs_now(&self) -> Option<NodeId> {
        self.entered.last().map(|now| now.raw)
    }

    fn push_effect(&mut self, effect: AppEffect) {
        self.effects.push(TaggedEffect {
            stack: self.entered.iter().map(|now| now.raw).collect(),
            slots: None,
            effect,
        });
    }

    /// `request_redraw` queues an [`AppEffect::Redraw`] effect.
    pub fn request_redraw(&mut self) {
        if !self.effects.iter().any(|t| t.effect == AppEffect::Redraw) {
            self.push_effect(AppEffect::Redraw);
        }
    }

    /// `request_layout` marks the tree for relayout and queues a redraw.
    pub fn request_layout(&mut self) {
        self.needs_layout = true;
        self.request_redraw();
    }

    /// `set_cursor` queues an [`AppEffect::SetCursor`] effect.
    pub fn set_cursor(&mut self, cursor: Cursor) {
        self.push_effect(AppEffect::SetCursor(cursor));
    }

    /// `set_clipboard` queues an [`AppEffect::Clipboard`] effect.
    pub fn set_clipboard(&mut self, text: String) {
        self.push_effect(AppEffect::Clipboard(text));
    }

    /// `announce` queues a spoken announcement effect and matching accessibility event.
    pub fn announce(&mut self, announcement: Announcement) {
        self.push_effect(AppEffect::Announce(announcement.clone()));
        self.a11y_events.push(A11yEvent::Announcement(announcement));
    }

    /// `show_menu` opens a context menu at `local_at`, translated into window points.
    pub fn show_menu(&mut self, spec: MenuSpec, local_at: Point) {
        let at = local_at.offset(self.origin.x, self.origin.y);
        self.push_effect(AppEffect::ShowMenu {
            opener: self.runs_now(),
            spec,
            at,
        });
    }

    /// `request_focus` asks [`crate::App`] to move keyboard focus to `target`.
    pub fn request_focus(&mut self, target: Option<NodeId>) {
        self.focus_request = Some(target);
    }

    /// `capture_pointer` routes pointer moves and releases to the widget that calls it, until
    /// released. That widget then holds the capture under `target`.
    pub fn capture_pointer(&mut self, target: NodeId) {
        let Some(holder) = self.runs_now() else {
            return;
        };
        self.pointer_capture = Some(Some(PointerCapture {
            target,
            holder,
            origin: self.origin,
            live: true,
            button: None,
            focus_stop: None,
        }));
    }

    /// `release_pointer` clears any active pointer capture.
    pub fn release_pointer(&mut self) {
        self.pointer_capture = Some(None);
    }

    /// `emit_a11y` queues an explicit [`A11yEvent`] for the next snapshot revision.
    pub fn emit_a11y(&mut self, event: A11yEvent) {
        self.a11y_events.push(event);
    }

    pub(crate) fn into_outcome(self) -> EventOutcome {
        EventOutcome {
            effects: self.effects,
            a11y_events: self.a11y_events,
            focus_request: self.focus_request,
            pointer_capture: self.pointer_capture,
            needs_layout: self.needs_layout,
        }
    }
}
