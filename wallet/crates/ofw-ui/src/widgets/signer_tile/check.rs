//! This module implements the internal `Role::CheckBox` child widget used by [`super::SignerTile`].

use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use super::paint_icons::paint_checkbox_box;
use crate::access::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11yValue, NodeId, Role, States,
};
use crate::action_scope::run_with_action_cx;
use crate::event::{AppEffect, Cursor, Event, Handled, Key, MouseButton};
use crate::event_cx::Entry;
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::{Theme, DEFAULT_TARGET_SIZE};
use crate::widget::{EventCx, LayoutCx, Widget};

pub(super) type ToggleHandler = Box<dyn FnMut(&dyn Widget, bool, &mut EventCx)>;

pub(super) struct SignerCheckBox {
    id: NodeId,
    label: String,
    checked: bool,
    disabled: bool,
    size: Size,
    last_theme: Theme,
    on_toggle: Option<ToggleHandler>,
    pending_effects: Vec<AppEffect>,
    pending_a11y: Vec<A11yEvent>,
    pending_focus: Option<Option<NodeId>>,
}

impl SignerCheckBox {
    pub(super) fn new(label: String, checked: bool) -> SignerCheckBox {
        SignerCheckBox {
            id: NodeId::next(),
            label,
            checked,
            disabled: false,
            size: Size::new(DEFAULT_TARGET_SIZE, DEFAULT_TARGET_SIZE),
            last_theme: Theme::light(),
            on_toggle: None,
            pending_effects: Vec::new(),
            pending_a11y: Vec::new(),
            pending_focus: None,
        }
    }

    pub(super) fn with_id(mut self, id: NodeId) -> SignerCheckBox {
        self.id = id;
        self
    }

    pub(super) fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
    }

    pub(super) fn is_checked(&self) -> bool {
        self.checked
    }

    pub(super) fn set_checked(&mut self, checked: bool) {
        self.checked = checked;
    }

    pub(super) fn on_toggle(
        mut self,
        handler: impl FnMut(&dyn Widget, bool, &mut EventCx) + 'static,
    ) -> SignerCheckBox {
        self.on_toggle = Some(Box::new(handler));
        self
    }

    fn is_interactive(&self) -> bool {
        !self.disabled && !self.size.is_empty()
    }

    fn local_rect(&self) -> Rect {
        Rect::from_origin_size(Point::ZERO, self.size)
    }

    fn toggle_in_event(&mut self, cx: &mut EventCx) {
        self.checked = !self.checked;
        let next = self.checked;
        if let Some(mut cb) = self.on_toggle.take() {
            let res = catch_unwind(AssertUnwindSafe(|| cb(self, next, cx)));
            self.on_toggle = Some(cb);
            if let Err(payload) = res {
                resume_unwind(payload);
            }
        }
        cx.request_layout(self);
    }

    fn toggle_from_a11y(&mut self) {
        self.checked = !self.checked;
        let next = self.checked;
        let Some(mut cb) = self.on_toggle.take() else {
            return;
        };
        let (entry, theme) = (Entry::of(0, self), self.last_theme);
        let res = catch_unwind(AssertUnwindSafe(|| {
            run_with_action_cx(entry, theme, |cx| cb(self, next, cx))
        }));
        self.on_toggle = Some(cb);
        match res {
            Ok(out) => {
                self.pending_effects
                    .extend(out.effects.into_iter().map(|t| t.effect));
                self.pending_a11y.extend(out.a11y_events);
                if let Some(req) = out.callbacks.last().map(|r| r.0) {
                    self.pending_focus = Some(req);
                }
            }
            Err(payload) => resume_unwind(payload),
        }
    }

    fn handle_pointer(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match *ev {
            Event::MouseMove { at, .. } if self.local_rect().contains(at) => {
                let c = if self.disabled {
                    Cursor::NotAllowed
                } else {
                    Cursor::Pointer
                };
                cx.set_cursor(self, c);
                Handled::No
            }
            Event::MouseDown {
                at,
                button: MouseButton::Left,
                ..
            } => self.handle_down(cx, at),
            Event::MouseUp {
                at,
                button: MouseButton::Left,
                ..
            } => self.handle_up(cx, at),
            _ => Handled::No,
        }
    }

    fn handle_down(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        if !self.is_interactive() || !self.local_rect().contains(at) {
            return Handled::No;
        }
        cx.request_focus(self, Some(self.id));
        cx.capture_pointer(self, self.id);
        cx.set_cursor(self, Cursor::Pointer);
        Handled::Yes
    }

    fn handle_up(&mut self, cx: &mut EventCx, at: Point) -> Handled {
        if !cx.has_pointer_capture(self, self.id) {
            return Handled::No;
        }
        cx.release_pointer(self);
        if self.is_interactive() && self.local_rect().contains(at) {
            self.toggle_in_event(cx);
        }
        Handled::Yes
    }
}

impl Widget for SignerCheckBox {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.last_theme = *cx.theme();
        let w = DEFAULT_TARGET_SIZE.min(non_neg(max.w));
        let h = DEFAULT_TARGET_SIZE.min(non_neg(max.h));
        self.size = Size::new(w, h);
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        paint_checkbox_box(cx, self.size, self.checked, self.disabled);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) {
            return Handled::No;
        }
        if let Event::Key {
            key: Key::Space,
            mods,
            down: true,
        } = *ev
        {
            if self.is_interactive() && !mods.any() && cx.is_focused(self, self.id) {
                self.toggle_in_event(cx);
                return Handled::Yes;
            }
            return Handled::No;
        }
        self.handle_pointer(cx, ev)
    }

    fn focusable(&self) -> bool {
        self.is_interactive()
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::CheckBox,
            &self.label,
            builder.bounds(self.size),
        );
        node.value = Some(A11yValue::Bool(self.checked));
        node.states.set(States::CHECKED, self.checked);
        node.states.set(States::DISABLED, self.disabled);
        if self.is_interactive() {
            node.states.insert(States::FOCUSABLE);
            node.actions.toggle = true;
            node.actions.press = true;
            node.actions.focus = true;
        }
        Some(builder.add_leaf(node))
    }

    fn perform_a11y(&mut self, id: NodeId, action: A11yAction, _: Option<A11yValue>) -> A11yResult {
        if id != self.id {
            return A11yResult::Unsupported;
        }
        if !self.is_interactive() {
            return A11yResult::Rejected;
        }
        match action {
            A11yAction::Focus => A11yResult::Handled,
            A11yAction::Toggle | A11yAction::Press => {
                self.toggle_from_a11y();
                A11yResult::Handled
            }
            _ => A11yResult::Unsupported,
        }
    }

    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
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
