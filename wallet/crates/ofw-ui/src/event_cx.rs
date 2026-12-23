//! This module defines [`EventCx`] and the [`EventOutcome`] it hands back to [`crate::App`].

use crate::access::{A11yEvent, A11yKey, Announcement, NodeId, NodeIdMap};
use crate::access_builder::Kid;
use crate::access_record::Records;
use crate::app_a11y::BuildRecord;
use crate::app_secure::TaggedEffect;
use crate::event::{AppEffect, Cursor, MenuSpec};
use crate::geometry::Point;
use crate::pointer_capture::PointerCapture;
use crate::render::Fonts;
use crate::theme::Theme;
use crate::widget::Widget;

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
    pub(crate) wipe_event: bool,
    pub(crate) refused_edit: bool,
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
    wipe_event: bool,
    refused_edit: bool,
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
            wipe_event: false,
            refused_edit: false,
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

    /// `runs_for` reports whether the toolkit entered `caller` for the event running now. A
    /// container that calls a child's `event` directly never enters the child, so this returns
    /// false and every widget-scoped effect and query fails closed.
    pub fn runs_for(&self, caller: &dyn Widget) -> bool {
        self.entered
            .last()
            .and_then(|now| now.caller)
            .is_some_and(|entered| entered == Kid::of(caller))
    }

    /// `is_focused` reports whether `id` holds keyboard focus for `caller`. Any id of the focused
    /// node's key counts, because it resolves to the node's live id. The focus target must
    /// be `caller` or a widget below it. A field that receives forwarded edits counts as
    /// the target even when its wrapper declares the stop. The caller must be running now.
    pub fn is_focused(&self, caller: &dyn Widget, id: NodeId) -> bool {
        if !self.runs_for(caller) {
            return false;
        }
        let Some(focused) = self.focused.filter(|&f| f == self.id_map.resolve_live(id)) else {
            return false;
        };
        let owner = self.records().focus_target(focused);
        let current = self.entered.last().map(|now| now.record);
        current
            .zip(owner)
            .is_some_and(|(current, owner)| self.records().holds(current, owner))
    }

    /// `has_pointer_capture` reports whether `caller` holds the pointer capture under `id`. The
    /// ids match when they resolve to one live id, and `caller` must be the widget entered now.
    pub fn has_pointer_capture(&self, caller: &dyn Widget, id: NodeId) -> bool {
        if !self.runs_for(caller) {
            return false;
        }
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

    /// `request_redraw_internal` queues [`AppEffect::Redraw`] for toolkit-driven focus moves.
    pub(crate) fn request_redraw_internal(&mut self) {
        if !self.effects.iter().any(|t| t.effect == AppEffect::Redraw) {
            self.push_effect(AppEffect::Redraw);
        }
    }

    /// `request_redraw` queues an [`AppEffect::Redraw`] effect for `caller`.
    pub fn request_redraw(&mut self, caller: &dyn Widget) {
        if self.runs_for(caller) {
            self.request_redraw_internal();
        }
    }

    /// `request_layout` marks the tree for relayout and queues a redraw for `caller`.
    pub fn request_layout(&mut self, caller: &dyn Widget) {
        if self.runs_for(caller) {
            self.needs_layout = true;
            self.request_redraw_internal();
        }
    }

    /// `set_cursor` queues an [`AppEffect::SetCursor`] effect for `caller`.
    pub fn set_cursor(&mut self, caller: &dyn Widget, cursor: Cursor) {
        if self.runs_for(caller) {
            self.push_effect(AppEffect::SetCursor(cursor));
        }
    }

    /// `set_clipboard` queues an [`AppEffect::Clipboard`] effect for `caller`.
    pub fn set_clipboard(&mut self, caller: &dyn Widget, text: String) {
        if self.runs_for(caller) {
            self.push_effect(AppEffect::Clipboard(text));
        }
    }

    /// `announce` queues a spoken announcement and matching accessibility event for `caller`.
    pub fn announce(&mut self, caller: &dyn Widget, announcement: Announcement) {
        if !self.runs_for(caller) {
            return;
        }
        self.push_effect(AppEffect::Announce(announcement.clone()));
        self.a11y_events.push(A11yEvent::Announcement(announcement));
    }

    /// `show_menu` opens a context menu for `caller` at `local_at`, translated into window points.
    pub fn show_menu(&mut self, caller: &dyn Widget, spec: MenuSpec, local_at: Point) {
        if !self.runs_for(caller) {
            return;
        }
        let at = local_at.offset(self.origin.x, self.origin.y);
        self.push_effect(AppEffect::ShowMenu {
            opener: self.runs_now(),
            spec,
            at,
        });
    }

    /// `request_focus` asks [`crate::App`] to move keyboard focus to `target` for `caller`.
    pub fn request_focus(&mut self, caller: &dyn Widget, target: Option<NodeId>) {
        if self.runs_for(caller) {
            self.focus_request = Some(target);
        }
    }

    /// `capture_pointer` routes pointer moves and releases to `caller` under `target` until
    /// released.
    pub fn capture_pointer(&mut self, caller: &dyn Widget, target: NodeId) {
        if !self.runs_for(caller) {
            return;
        }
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

    /// `release_pointer` clears any active pointer capture for `caller`.
    pub fn release_pointer(&mut self, caller: &dyn Widget) {
        if self.runs_for(caller) {
            self.pointer_capture = Some(None);
        }
    }

    /// `emit_a11y` queues an explicit [`A11yEvent`] for `caller`.
    pub fn emit_a11y(&mut self, caller: &dyn Widget, event: A11yEvent) {
        if self.runs_for(caller) {
            self.a11y_events.push(event);
        }
    }

    // A cancelled preedit must never generate a composition commit.
    pub(crate) fn refuse_edit(&mut self, caller: &dyn Widget) {
        if self.runs_for(caller) {
            self.wipe_event = true;
            self.refused_edit = true;
        }
    }

    pub(crate) fn into_outcome(self) -> EventOutcome {
        EventOutcome {
            effects: self.effects,
            a11y_events: self.a11y_events,
            focus_request: self.focus_request,
            pointer_capture: self.pointer_capture,
            needs_layout: self.needs_layout,
            wipe_event: self.wipe_event,
            refused_edit: self.refused_edit,
        }
    }
}
