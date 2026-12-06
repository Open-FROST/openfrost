//! This module defines the [`Widget`] trait together with [`LayoutCx`] and [`EventCx`].

use ofw_font::layout_line;

use crate::access::{
    A11yAction, A11yBuilder, A11yEvent, A11yKey, A11yResult, A11yValue, Announcement, NodeId,
    NodeIdMap,
};
use crate::event::{AppEffect, Cursor, Event, Handled, MenuSpec, MouseButton};
use crate::focus::ModalReach;
use crate::geometry::{Point, Rect, Size};
use crate::render::{Fonts, PaintCx};
use crate::theme::{TextStyle, Theme};

/// `Widget` is the retained-mode building block for layout, painting, input and accessibility.
pub trait Widget {
    /// `id` returns this widget's stable [`NodeId`].
    fn id(&self) -> NodeId;

    /// `layout` measures and arranges this widget within `max` logical points.
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size;

    /// `paint` draws this widget into `cx` in local logical coordinates.
    fn paint(&self, cx: &mut PaintCx);

    /// `event` handles one input event and reports whether routing should stop.
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled;

    /// `focusable` reports whether Tab focus traversal can land on this widget.
    fn focusable(&self) -> bool {
        false
    }

    /// `focus_stops` returns the ordered [`NodeId`] tab stops owned by this widget.
    ///
    /// A widget must return only identifiers that it publishes itself in [`Widget::build_a11y`].
    fn focus_stops(&self) -> Vec<NodeId> {
        if self.focusable() {
            vec![self.id()]
        } else {
            Vec::new()
        }
    }

    /// `build_a11y` emits semantic nodes into `builder`, returning `None` for paint-only parts.
    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId>;

    /// `perform_a11y` runs an accessibility action through the same command path as user input.
    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        value: Option<A11yValue>,
    ) -> A11yResult;

    /// `children` returns borrowed child widgets in tree order.
    fn children(&self) -> Vec<&dyn Widget>;

    /// `children_mut` returns mutable child widgets in tree order.
    fn children_mut(&mut self) -> Vec<&mut dyn Widget>;

    /// `take_effects` drains optional [`AppEffect`] values queued outside [`Widget::event`].
    fn take_effects(&mut self) -> Vec<AppEffect> {
        Vec::new()
    }

    /// `take_a11y_events` drains optional explicit [`A11yEvent`] values queued by the widget.
    fn take_a11y_events(&mut self) -> Vec<A11yEvent> {
        Vec::new()
    }

    /// `take_focus_request` drains an optional focus change queued outside [`Widget::event`].
    fn take_focus_request(&mut self) -> Option<Option<NodeId>> {
        None
    }
}

/// `LayoutCx` supplies the active theme, fonts and display scale during [`Widget::layout`].
pub struct LayoutCx<'a> {
    theme: &'a Theme,
    fonts: &'a Fonts,
    scale: f32,
}

impl<'a> LayoutCx<'a> {
    pub(crate) fn new(theme: &'a Theme, fonts: &'a Fonts, scale: f32) -> LayoutCx<'a> {
        LayoutCx {
            theme,
            fonts,
            scale,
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

    /// `scale` returns the display scale factor.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// `line_height` returns the logical line height for `style`.
    pub fn line_height(&self, style: TextStyle) -> f32 {
        let px = self.theme.font_size(style);
        self.fonts.for_style(style).line_metrics(px).height()
    }

    /// `measure_line` measures one line of `text` in logical points.
    pub fn measure_line(&self, text: &str, style: TextStyle) -> Size {
        let px = self.theme.font_size(style);
        let font = self.fonts.for_style(style);
        let line = layout_line(font, text, px);
        Size::new(line.width, font.line_metrics(px).height())
    }
}

pub(crate) struct EventOutcome {
    pub(crate) effects: Vec<AppEffect>,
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
    /// This flag turns false once the capturing widget leaves the tree. The capture then
    /// swallows events until the release, even if a new widget takes the same id.
    pub(crate) live: bool,
    /// This field names the button whose press started the capture. A capture that another
    /// event started takes the earliest button still held, or `None` when no button is down.
    pub(crate) button: Option<MouseButton>,
    /// This field records the keyboard focus node active when the capture settled, so moving
    /// focus away ends the capture.
    pub(crate) focus_stop: Option<NodeId>,
}

impl PointerCapture {
    /// `started_by` records the button that the capture ends with. That is the button of `ev`
    /// when `ev` is a press, or else the earliest of the `held` buttons.
    pub(crate) fn started_by(self, ev: &Event, held: &[MouseButton]) -> PointerCapture {
        let button = match *ev {
            Event::MouseDown { button, .. } => Some(button),
            _ => held.first().copied(),
        };
        PointerCapture { button, ..self }
    }

    /// `ends_at` reports whether the release of `button` ends the capture. Another button's
    /// release during a drag leaves the capture in place.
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
    effects: Vec<AppEffect>,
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

    /// `routes_pointer` reports whether pointer input may reach `widget`. It fails only while a
    /// modal is open, for a widget outside the modal that routes to nothing inside it.
    pub(crate) fn routes_pointer(&self, widget: &dyn Widget) -> bool {
        let id = self.id_map.resolve_live(widget.id());
        self.modal.as_ref().is_none_or(|m| m.routes_pointer(id))
    }

    /// `takes_keys` reports whether keyboard input may reach `widget`. While a modal is open, only
    /// the widgets inside it take keys, so no ancestor acts on a key the modal declined.
    pub(crate) fn takes_keys(&self, widget: &dyn Widget) -> bool {
        let id = self.id_map.resolve_live(widget.id());
        self.modal.as_ref().is_none_or(|m| m.takes_keys(id))
    }

    /// `request_redraw` queues an [`AppEffect::Redraw`] effect.
    pub fn request_redraw(&mut self) {
        if !self.effects.contains(&AppEffect::Redraw) {
            self.effects.push(AppEffect::Redraw);
        }
    }

    /// `request_layout` marks the tree for relayout and queues a redraw.
    pub fn request_layout(&mut self) {
        self.needs_layout = true;
        self.request_redraw();
    }

    /// `set_cursor` queues an [`AppEffect::SetCursor`] effect.
    pub fn set_cursor(&mut self, cursor: Cursor) {
        self.effects.push(AppEffect::SetCursor(cursor));
    }

    /// `set_clipboard` queues an [`AppEffect::Clipboard`] effect.
    pub fn set_clipboard(&mut self, text: String) {
        self.effects.push(AppEffect::Clipboard(text));
    }

    /// `announce` queues a spoken announcement effect and matching accessibility event.
    pub fn announce(&mut self, announcement: Announcement) {
        self.effects.push(AppEffect::Announce(announcement.clone()));
        self.a11y_events.push(A11yEvent::Announcement(announcement));
    }

    /// `show_menu` opens a context menu at `local_at`, translated into window points.
    pub fn show_menu(&mut self, spec: MenuSpec, local_at: Point) {
        let window_point = local_at.offset(self.origin.x, self.origin.y);
        self.effects.push(AppEffect::ShowMenu(spec, window_point));
    }

    /// `request_focus` asks [`crate::App`] to move keyboard focus to `target`.
    pub fn request_focus(&mut self, target: Option<NodeId>) {
        self.focus_request = Some(target);
    }

    /// `capture_pointer` routes pointer moves and releases to `target` until released. Captured
    /// points are local to the current widget origin, so a widget captures for itself.
    pub fn capture_pointer(&mut self, target: NodeId) {
        // The capture keeps the widget's own id, which an alias from `id_for_key` maps back to.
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
    /// While a modal is open, a child that neither sits inside it nor routes to it gets nothing.
    pub fn dispatch_child(&mut self, rect: Rect, child: &mut dyn Widget, ev: &Event) -> Handled {
        if !self.routes_pointer(child) {
            return Handled::No;
        }
        let saved = self.origin;
        self.origin = self.origin.offset(rect.x, rect.y);
        let local = translate_event(ev, rect.origin());
        let handled = child.event(self, &local);
        self.origin = saved;
        handled
    }

    pub(crate) fn with_origin<R>(
        &mut self,
        origin: Point,
        f: impl FnOnce(&mut EventCx<'_>) -> R,
    ) -> R {
        let saved = self.origin;
        self.origin = origin;
        let out = f(self);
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
