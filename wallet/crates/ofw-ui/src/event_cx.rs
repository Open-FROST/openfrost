//! This module defines [`EventCx`], [`PointerCapture`] and pointer coordinate translation.

use crate::access::{A11yEvent, A11yKey, A11ySnapshot, Announcement, NodeId, NodeIdMap, States};
use crate::app_secure::TaggedEffect;
use crate::event::{AppEffect, Cursor, Event, Handled, MenuSpec, MouseButton};
use crate::focus::ModalReach;
use crate::geometry::{Point, Rect};
use crate::render::Fonts;
use crate::theme::Theme;
use crate::widget::Widget;

pub(crate) struct EventOutcome {
    pub(crate) effects: Vec<TaggedEffect>,
    pub(crate) a11y_events: Vec<A11yEvent>,
    pub(crate) focus_request: Option<Option<NodeId>>,
    pub(crate) pointer_capture: Option<Option<PointerCapture>>,
    pub(crate) needs_layout: bool,
}

/// `PointerCapture` names the widget that holds the pointer and its window origin at capture time,
/// so captured points translate without help from the accessibility tree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PointerCapture {
    pub(crate) target: NodeId,
    pub(crate) origin: Point,
    pub(crate) live: bool,
    pub(crate) button: Option<MouseButton>,
    /// This field records the keyboard focus node active when the capture settled, so moving
    /// focus away ends the capture.
    pub(crate) focus_stop: Option<NodeId>,
}

impl PointerCapture {
    pub(crate) fn started_by(self, ev: &Event, held: &[MouseButton]) -> PointerCapture {
        let button = match *ev {
            Event::MouseDown { button, .. } => Some(button),
            _ => held.first().copied(),
        };
        PointerCapture { button, ..self }
    }

    pub(crate) fn ends_at(&self, button: MouseButton) -> bool {
        self.button.is_none_or(|own| own == button)
    }
}

/// `EventCx` collects side effects, focus requests and accessibility events during input handling.
pub struct EventCx<'a> {
    theme: &'a Theme,
    fonts: &'a Fonts,
    id_map: &'a mut NodeIdMap,
    origin: Point,
    focused: Option<NodeId>,
    focused_raw: Option<NodeId>,
    active_capture: Option<NodeId>,
    modal: Option<ModalReach>,
    widget_stack: Vec<NodeId>,
    effects: Vec<TaggedEffect>,
    a11y_events: Vec<A11yEvent>,
    focus_request: Option<Option<NodeId>>,
    pointer_capture: Option<Option<PointerCapture>>,
    needs_layout: bool,
}

impl<'a> EventCx<'a> {
    pub(crate) fn new(
        theme: &'a Theme,
        fonts: &'a Fonts,
        id_map: &'a mut NodeIdMap,
        focused: Option<NodeId>,
        focused_raw: Option<NodeId>,
        active_capture: Option<NodeId>,
        modal: Option<ModalReach>,
    ) -> EventCx<'a> {
        EventCx {
            theme,
            fonts,
            id_map,
            origin: Point::ZERO,
            focused,
            focused_raw,
            active_capture,
            modal,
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

    /// `is_focused` reports whether `id` holds keyboard focus.
    pub fn is_focused(&self, id: NodeId) -> bool {
        self.focused == Some(id) || self.focused_raw == Some(id)
    }

    /// `has_pointer_capture` reports whether `id` currently holds the pointer capture.
    pub fn has_pointer_capture(&self, id: NodeId) -> bool {
        let raw = self.id_map.raw_widget_id(id);
        match self.pointer_capture {
            Some(Some(capture)) => capture.live && capture.target == raw,
            Some(None) => false,
            None => self.active_capture == Some(raw),
        }
    }

    pub(crate) fn id_map(&self) -> &NodeIdMap {
        self.id_map
    }

    pub(crate) fn routes_pointer(&self, widget: &dyn Widget) -> bool {
        let id = self.id_map.resolve_live(widget.id());
        self.modal.as_ref().is_none_or(|m| m.routes_pointer(id))
    }

    pub(crate) fn takes_keys(&self, widget: &dyn Widget, snapshot: &A11ySnapshot) -> bool {
        let id = self.id_map.resolve_live(widget.id());
        if !self.modal.as_ref().is_none_or(|m| m.takes_keys(id)) {
            return false;
        }
        snapshot.node(id).is_none_or(|node| {
            !node.states.contains(States::DISABLED) && !node.states.contains(States::INACCESSIBLE)
        })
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
            target: self.id_map.raw_widget_id(target),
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

fn translate_event(ev: &Event, origin: Point) -> Event {
    let p = |at: Point| Point::new(at.x - origin.x, at.y - origin.y);
    match *ev {
        Event::MouseDown {
            at,
            button,
            mods,
            clicks,
        } => Event::MouseDown {
            at: p(at),
            button,
            mods,
            clicks,
        },
        Event::MouseUp { at, button, mods } => Event::MouseUp {
            at: p(at),
            button,
            mods,
        },
        Event::MouseMove { at, mods } => Event::MouseMove { at: p(at), mods },
        Event::Scroll { dx, dy, at } => Event::Scroll { dx, dy, at: p(at) },
        _ => ev.clone(),
    }
}
