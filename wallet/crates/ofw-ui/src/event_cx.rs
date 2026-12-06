//! This module defines [`EventCx`] and the [`EventOutcome`] it hands back to [`crate::App`].

use std::collections::BTreeSet;

use crate::access::{A11yEvent, A11yKey, A11ySnapshot, Announcement, NodeId, NodeIdMap, States};
use crate::app_secure::TaggedEffect;
use crate::event::{AppEffect, Cursor, Event, Handled, MenuSpec};
use crate::geometry::{Point, Rect};
use crate::modal_reach::ModalReach;
use crate::pointer_capture::{translate_event, PointerCapture};
use crate::render::Fonts;
use crate::theme::Theme;
use crate::widget::Widget;

#[derive(Default)]
pub(crate) struct EventOutcome {
    pub(crate) effects: Vec<TaggedEffect>,
    pub(crate) a11y_events: Vec<A11yEvent>,
    pub(crate) focus_request: Option<Option<NodeId>>,
    pub(crate) pointer_capture: Option<Option<PointerCapture>>,
    pub(crate) needs_layout: bool,
}

/// `EventCx` collects side effects, focus requests and accessibility events during input handling.
pub struct EventCx<'a> {
    theme: &'a Theme,
    fonts: &'a Fonts,
    id_map: &'a mut NodeIdMap,
    origin: Point,
    focused: Option<NodeId>,
    active_capture: Option<NodeId>,
    modal: Option<ModalReach>,
    secure_widgets: &'a BTreeSet<NodeId>,
    widget_stack: Vec<NodeId>,
    effects: Vec<TaggedEffect>,
    a11y_events: Vec<A11yEvent>,
    focus_request: Option<Option<NodeId>>,
    pointer_capture: Option<Option<PointerCapture>>,
    needs_layout: bool,
}

impl<'a> EventCx<'a> {
    /// `new` builds the context for one event. `secure_widgets` holds the ids that tie a widget to
    /// a secure field, or to a node the seal removed, in the published snapshot's build.
    pub(crate) fn new(
        theme: &'a Theme,
        fonts: &'a Fonts,
        id_map: &'a mut NodeIdMap,
        focused: Option<NodeId>,
        active_capture: Option<NodeId>,
        modal: Option<ModalReach>,
        secure_widgets: &'a BTreeSet<NodeId>,
    ) -> EventCx<'a> {
        EventCx {
            theme,
            fonts,
            id_map,
            origin: Point::ZERO,
            focused,
            active_capture,
            modal,
            secure_widgets,
            widget_stack: Vec::new(),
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
    /// counts, because it resolves to the node's live id.
    pub fn is_focused(&self, id: NodeId) -> bool {
        self.focused == Some(self.id_map.resolve_live(id))
    }

    /// `has_pointer_capture` reports whether `id` currently holds the pointer capture. The ids
    /// match when they resolve to one live id.
    pub fn has_pointer_capture(&self, id: NodeId) -> bool {
        let live = |id: NodeId| self.id_map.resolve_live(id);
        let target = match self.pointer_capture {
            Some(Some(capture)) => capture.live.then_some(capture.target),
            Some(None) => None,
            None => self.active_capture,
        };
        target.is_some_and(|target| live(target) == live(id))
    }

    pub(crate) fn id_map(&self) -> &NodeIdMap {
        self.id_map
    }

    /// `routes_pointer` reports whether pointer input may reach `widget` or pass through it to a
    /// widget below. An open modal decides by the nodes each widget published.
    pub(crate) fn routes_pointer(&self, widget: &dyn Widget) -> bool {
        self.modal
            .as_ref()
            .is_none_or(|m| m.routes_pointer(widget.id()))
    }

    /// `takes_keys` reports whether keyboard input may reach `widget`. While a modal is open, only
    /// a widget inside it does, as the nodes each widget published decide. A widget without a node
    /// in `snapshot` takes keys only when neither it nor an ancestor on this dispatch is secure. A
    /// paint-only widget beside a secure field still does.
    pub(crate) fn takes_keys(&self, widget: &dyn Widget, snapshot: &A11ySnapshot) -> bool {
        if !self
            .modal
            .as_ref()
            .is_none_or(|m| m.takes_keys(widget.id()))
        {
            return false;
        }
        let id = self.id_map.resolve_live(widget.id());
        match snapshot.node(id) {
            Some(node) => {
                !node.states.contains(States::DISABLED)
                    && !node.states.contains(States::INACCESSIBLE)
            }
            None => !self.within_secure(widget),
        }
    }

    /// `within_secure` reports whether `widget` or one of its ancestors on the emitter chain is
    /// secure. `widget` itself is not on the chain yet.
    fn within_secure(&self, widget: &dyn Widget) -> bool {
        let secure = |id: &NodeId| self.secure_widgets.contains(id);
        secure(&widget.id()) || self.widget_stack.iter().any(secure)
    }

    fn push_effect(&mut self, effect: AppEffect) {
        self.effects.push(TaggedEffect {
            stack: self.widget_stack.clone(),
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
            opener: self.widget_stack.last().copied(),
            spec,
            at,
        });
    }

    /// `request_focus` asks [`crate::App`] to move keyboard focus to `target`.
    pub fn request_focus(&mut self, target: Option<NodeId>) {
        self.focus_request = Some(target);
    }

    /// `capture_pointer` routes pointer moves and releases to `target` until released.
    pub fn capture_pointer(&mut self, target: NodeId) {
        self.pointer_capture = Some(Some(PointerCapture {
            target,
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

    /// `dispatch_child` delivers `ev` to `child`, translating pointer points into child space.
    pub fn dispatch_child(&mut self, rect: Rect, child: &mut dyn Widget, ev: &Event) -> Handled {
        if !self.routes_pointer(child) {
            return Handled::No;
        }
        let next_origin = self.origin.offset(rect.x, rect.y);
        let local = translate_event(ev, rect.origin());
        self.with_widget_origin(child.id(), next_origin, |cx| child.event(cx, &local))
    }

    /// `within` runs `f` with the widget `raw_id` on the emitter chain and the origin unchanged. A
    /// walk that passes through a widget on the way to its target thus tags the target's effects
    /// with it.
    pub(crate) fn within<R>(&mut self, raw_id: NodeId, f: impl FnOnce(&mut EventCx<'_>) -> R) -> R {
        let origin = self.origin;
        self.with_widget_origin(raw_id, origin, f)
    }

    /// `with_widget_origin` runs `f` for the widget `raw_id` at `origin`. The emitter chain holds
    /// raw widget ids, so the clipboard guard matches them against each publish's secure widgets.
    pub(crate) fn with_widget_origin<R>(
        &mut self,
        raw_id: NodeId,
        origin: Point,
        f: impl FnOnce(&mut EventCx<'_>) -> R,
    ) -> R {
        let saved = self.origin;
        self.origin = origin;
        self.widget_stack.push(raw_id);
        let out = f(self);
        let _ = self.widget_stack.pop();
        self.origin = saved;
        out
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
