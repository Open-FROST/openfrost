//! This module implements [`Button`], an interactive push button supporting keyboard, pointer and
//! accessibility activation.

mod input;
mod paint;

use crate::access_escape::paint_label;

use crate::access::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11yValue, NodeId, Role, States,
};
use crate::event::{AppEffect, Event, Handled};
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::{FocusRingStyle, TextStyle, Theme, DEFAULT_TARGET_SIZE};
use crate::widget::{EventCx, LayoutCx, Widget};

const MAX_LABEL_CHARS: usize = 160;
const FALLBACK_LABEL: &str = "Button";
pub(super) const PAD_X: f32 = 12.0;
const PAD_Y: f32 = 6.0;

pub(super) type PressHandler = Box<dyn FnMut(&Button, &mut EventCx)>;

/// `Button` renders an accessible push button with normal, primary, pressed and disabled styles.
pub struct Button {
    pub(super) id: NodeId,
    pub(super) label: String,
    name: crate::A11yText,
    description: Option<crate::A11yText>,
    pub(super) primary: bool,
    pub(super) disabled: bool,
    pub(super) pressed: bool,
    pub(super) capturing: bool,
    pub(super) focus_ring: FocusRingStyle,
    pub(super) size: Size,
    pub(super) last_theme: Theme,
    pub(super) on_press: Option<PressHandler>,
    pub(super) pending_effects: Vec<AppEffect>,
    pub(super) pending_a11y: Vec<A11yEvent>,
    pub(super) pending_focus: Option<Option<NodeId>>,
}

impl Button {
    /// `new` builds a button with a sanitized `text` label, using `"Button"` when blank.
    pub fn new(text: impl Into<String>) -> Button {
        let text = text.into();
        Button {
            id: NodeId::next(),
            label: sanitize_label(&text),
            name: crate::access_escape::a11y_label(&text, FALLBACK_LABEL),
            description: None,
            primary: false,
            disabled: false,
            pressed: false,
            capturing: false,
            focus_ring: FocusRingStyle::Default,
            size: Size::ZERO,
            last_theme: Theme::light(),
            on_press: None,
            pending_effects: Vec::new(),
            pending_a11y: Vec::new(),
            pending_focus: None,
        }
    }

    /// Attach a short accessible explanation to the button.
    pub fn description(mut self, raw: &str) -> Self {
        self.description = Some(crate::access_escape::a11y_label(raw, ""));
        self
    }

    /// `with_id` assigns an explicit [`NodeId`] to this button.
    pub fn with_id(mut self, id: NodeId) -> Button {
        self.id = id;
        self
    }

    /// `primary` styles this button as the screen's primary action.
    pub fn primary(mut self) -> Button {
        self.primary = true;
        self
    }

    /// `disabled` configures whether this button rejects interaction.
    pub fn disabled(mut self, disabled: bool) -> Button {
        self.set_disabled(disabled);
        self
    }

    /// `set_disabled` updates whether this button rejects interaction.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
        if disabled {
            self.capturing = false;
            self.pressed = false;
        }
    }

    /// `focus_ring_style` selects the focus indicator colour scheme for this button.
    pub fn focus_ring_style(mut self, style: FocusRingStyle) -> Button {
        self.focus_ring = style;
        self
    }

    /// `on_press` registers the handler invoked on click, `Enter`, `Space` or accessibility press.
    pub fn on_press(mut self, handler: impl FnMut(&Button, &mut EventCx) + 'static) -> Button {
        self.on_press = Some(Box::new(handler));
        self
    }

    /// `label` returns the sanitized visible label of this button.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// `is_disabled` reports whether this button is disabled.
    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// `is_primary` reports whether this button uses primary styling.
    pub fn is_primary(&self) -> bool {
        self.primary
    }

    pub(super) fn text_style(&self) -> TextStyle {
        if self.primary && !self.disabled {
            TextStyle::Strong
        } else {
            TextStyle::Body
        }
    }

    pub(super) fn local_rect(&self) -> Rect {
        Rect::from_origin_size(Point::ZERO, self.size)
    }
}

impl Widget for Button {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.last_theme = *cx.theme();
        let measured = cx.measure_line(&self.label, self.text_style());
        let w = (non_neg(measured.w) + PAD_X * 2.0)
            .max(DEFAULT_TARGET_SIZE)
            .min(non_neg(max.w));
        let h = (non_neg(measured.h) + PAD_Y * 2.0)
            .max(DEFAULT_TARGET_SIZE)
            .min(non_neg(max.h));
        self.size = Size::new(w, h);
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        self.paint_button(cx);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.handle_event(cx, ev)
    }

    fn focusable(&self) -> bool {
        !self.disabled
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.id, Role::Button, &self.name, builder.bounds(self.size));
        node.description = self.description.clone();
        if self.disabled {
            node.states.insert(States::DISABLED);
        } else {
            node.states.insert(States::FOCUSABLE);
            node.actions.press = true;
            node.actions.focus = true;
        }
        Some(builder.add_leaf(node))
    }

    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _value: Option<A11yValue>,
    ) -> A11yResult {
        if id != self.id {
            return A11yResult::Unsupported;
        }
        if self.disabled {
            return A11yResult::Rejected;
        }
        match action {
            A11yAction::Focus => A11yResult::Handled,
            A11yAction::Press => {
                self.activate_from_a11y();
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

fn sanitize_label(raw: &str) -> String {
    let safe = paint_label(raw, MAX_LABEL_CHARS);
    if safe.trim().is_empty() {
        FALLBACK_LABEL.to_string()
    } else {
        safe
    }
}
