//! Specialized focus and accessibility gating test widgets.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, AppEffect, Event, EventCx, Handled,
    Key, LayoutCx, MenuEntry, MenuSpec, NodeId, PaintCx, Point, Rect, Role, Size, States, Widget,
};

pub struct MenuKeyWidget {
    pub id: NodeId,
    pub size: Size,
    pub effects: Vec<AppEffect>,
}

impl MenuKeyWidget {
    pub fn new(id: NodeId) -> MenuKeyWidget {
        MenuKeyWidget {
            id,
            size: Size::ZERO,
            effects: Vec::new(),
        }
    }
}

impl Widget for MenuKeyWidget {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        self.size = Size::new(80.0_f32.min(max.w), 32.0_f32.min(max.h));
        self.size
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if matches!(
            ev,
            Event::Key {
                key: Key::Menu,
                down: true,
                ..
            }
        ) {
            cx.show_menu(
                self,
                MenuSpec {
                    items: vec![MenuEntry::Separator],
                },
                Point::ZERO,
            );
            return Handled::Yes;
        }
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.id, Role::Button, "MenuKey", b.bounds(self.size));
        node.states = States::FOCUSABLE;
        node.actions.focus = true;
        node.actions.show_menu = true;
        Some(b.add_leaf(node))
    }
    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _v: Option<A11yValue>,
    ) -> A11yResult {
        if id == self.id && action == A11yAction::ShowMenu {
            self.effects.push(AppEffect::ShowMenu {
                opener: None,
                spec: MenuSpec {
                    items: vec![MenuEntry::Separator],
                },
                at: Point::ZERO,
            });
            return A11yResult::Handled;
        }
        A11yResult::Unsupported
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.effects)
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

pub struct GhostFocusable(pub NodeId);

impl Widget for GhostFocusable {
    fn id(&self) -> NodeId {
        self.0
    }
    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        Size::new(40.0_f32.min(max.w), 24.0_f32.min(max.h))
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, _b: &mut A11yBuilder) -> Option<NodeId> {
        None
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

pub struct PermissiveDisabled {
    pub id: NodeId,
    pub disabled: Rc<RefCell<bool>>,
    pub presses: Rc<RefCell<usize>>,
    pub size: Size,
}

impl Widget for PermissiveDisabled {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        self.size = Size::new(80.0_f32.min(max.w), 32.0_f32.min(max.h));
        self.size
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.id, Role::Button, "Permissive", b.bounds(self.size));
        node.states = States::FOCUSABLE;
        if *self.disabled.borrow() {
            node.states.insert(States::DISABLED);
        }
        node.actions.press = true;
        node.actions.focus = true;
        Some(b.add_leaf(node))
    }
    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _v: Option<A11yValue>,
    ) -> A11yResult {
        if id != self.id {
            return A11yResult::Unsupported;
        }
        if action == A11yAction::Press {
            *self.presses.borrow_mut() += 1;
            return A11yResult::Handled;
        }
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

pub struct NonFocusableClaimant(pub NodeId);

impl Widget for NonFocusableClaimant {
    fn id(&self) -> NodeId {
        self.0
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(60.0, 24.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.0,
            Role::Button,
            "NoFocus",
            Rect::new(0.0, 0.0, 60.0, 24.0),
        );
        node.actions.focus = true;
        Some(b.add_leaf(node))
    }
    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _v: Option<A11yValue>,
    ) -> A11yResult {
        if id == self.0 && action == A11yAction::Focus {
            return A11yResult::Handled;
        }
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

pub struct UnlockButton {
    pub id: NodeId,
    pub target_id: NodeId,
    pub target_disabled: Rc<RefCell<bool>>,
    pub size: Size,
}

impl Widget for UnlockButton {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, max: Size) -> Size {
        self.size = Size::new(80.0_f32.min(max.w), 32.0_f32.min(max.h));
        self.size
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if matches!(
            ev,
            Event::Key {
                key: Key::Enter,
                down: true,
                ..
            }
        ) {
            *self.target_disabled.borrow_mut() = false;
            cx.request_focus(self, Some(self.target_id));
            return Handled::Yes;
        }
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.id, Role::Button, "Unlock", b.bounds(self.size));
        node.states = States::FOCUSABLE;
        node.actions.focus = true;
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
