//! Shared mock widgets and recorders for headless macOS `NSAccessibility` tests.

use std::cell::Cell;
use std::rc::Rc;

use ofw_mac::effects::EffectHost;
use ofw_mac::menu::MacMenuItem;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yEvent, A11yNode, A11yResult, A11yValue, Actions, Announcement,
    AppEffect, Cursor, CustomAction, Event, EventCx, Handled, LayoutCx, NodeId, PaintCx, Point,
    Priority, Role, Size, States, Widget,
};

pub struct PressWidget {
    pub id: NodeId,
    pub presses: Rc<Cell<u32>>,
}

impl Widget for PressWidget {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(120.0, 36.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let bounds = b.bounds(Size::new(120.0, 36.0));
        let mut node = A11yNode::new(self.id, Role::Button, "Send", bounds);
        node.states = States::FOCUSABLE;
        node.actions.press = true;
        Some(b.add_leaf(node))
    }
    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _v: Option<A11yValue>,
    ) -> A11yResult {
        if id == self.id && action == A11yAction::Press {
            self.presses.set(self.presses.get() + 1);
            A11yResult::Handled
        } else {
            A11yResult::Unsupported
        }
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

pub struct SecureMock {
    pub id: NodeId,
    pub read_backs: Rc<Cell<u32>>,
    pub queued: Vec<AppEffect>,
}

impl Widget for SecureMock {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(160.0, 36.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let bounds = b.bounds(Size::new(160.0, 36.0));
        let mut node = A11yNode::new(self.id, Role::SecureTextField, "Device password", bounds);
        node.states = States::FOCUSABLE | States::EDITABLE;
        node.description = Some("7 characters".into());
        node.actions = Actions {
            custom: vec![CustomAction {
                id: "read_back".into(),
                name: "Read character count".into(),
            }],
            ..Actions::default()
        };
        Some(b.add_leaf(node))
    }
    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _v: Option<A11yValue>,
    ) -> A11yResult {
        if id == self.id && action == A11yAction::Custom("read_back".into()) {
            self.read_backs.set(self.read_backs.get() + 1);
            let msg = Announcement::polite("Device password has 7 characters.");
            self.queued.push(AppEffect::Announce(msg));
            A11yResult::Handled
        } else {
            A11yResult::Unsupported
        }
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        std::mem::take(&mut self.queued)
    }
    fn take_a11y_events(&mut self) -> Vec<A11yEvent> {
        Vec::new()
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

pub struct AnnounceRecorder(pub Vec<(String, Priority)>);

pub struct LockedAnnounceRecorder(pub Vec<(String, Priority)>);

impl EffectHost for LockedAnnounceRecorder {
    fn is_secure_focus(&self) -> bool {
        true
    }
    fn is_locked(&self) -> bool {
        true
    }
    fn set_cursor(&mut self, _cursor: Cursor) {}
    fn write_clipboard(&mut self, _text: &str) {}
    fn popup_context_menu(&mut self, _i: &[MacMenuItem], _a: Point) -> bool {
        false
    }
    fn replace_menu_opener(&mut self, _o: Option<NodeId>) -> Option<NodeId> {
        None
    }
    fn menu_opener(&self) -> Option<NodeId> {
        None
    }
    fn deliver_to_opener_mut(&mut self, _id: NodeId, _ev: &mut Event) {}
    fn take_right_down_point(&mut self) -> Option<Point> {
        None
    }
    fn dispatch_event(&mut self, _ev: Event) {}
    fn request_redraw(&mut self) {}
    fn announce(&mut self, announcement: &Announcement) {
        self.0
            .push((announcement.text.to_string(), announcement.priority));
    }
}

impl EffectHost for AnnounceRecorder {
    fn is_secure_focus(&self) -> bool {
        false
    }
    fn set_cursor(&mut self, _cursor: Cursor) {}
    fn write_clipboard(&mut self, _text: &str) {}
    fn popup_context_menu(&mut self, _i: &[MacMenuItem], _a: Point) -> bool {
        false
    }
    fn replace_menu_opener(&mut self, _o: Option<NodeId>) -> Option<NodeId> {
        None
    }
    fn menu_opener(&self) -> Option<NodeId> {
        None
    }
    fn deliver_to_opener_mut(&mut self, _id: NodeId, _ev: &mut Event) {}
    fn take_right_down_point(&mut self) -> Option<Point> {
        None
    }
    fn dispatch_event(&mut self, _ev: Event) {}
    fn request_redraw(&mut self) {}
    fn announce(&mut self, announcement: &Announcement) {
        self.0
            .push((announcement.text.to_string(), announcement.priority));
    }
}
