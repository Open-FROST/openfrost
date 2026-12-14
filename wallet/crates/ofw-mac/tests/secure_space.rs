//! These tests verify that the space bar types into a focused `SecureTextField` under an ancestor
//! that handles `Key::Space`, and that no other named key carries typed text in a direct batch.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_mac::events::{
    translate_key_event, MOD_ALT, MOD_CMD, MOD_SHIFT, VK_BACKSPACE, VK_DOWN, VK_END, VK_ESCAPE,
    VK_F1, VK_F12, VK_FORWARD_DELETE, VK_HOME, VK_KEYPAD_ENTER, VK_LEFT, VK_MENU, VK_PAGE_DOWN,
    VK_PAGE_UP, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
};
use ofw_mac::secure::{plan_key_down, KeyDownPlan};
use ofw_mac::text_input::{drive_batch, EventBatch};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, Event, EventCx, Handled, Key,
    LayoutCx, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};

const NO_BREAK_SPACE: &str = "\u{00A0}";

/// `SILENT_KEYS` pairs each named key code with a `characters` string AppKit reports for it.
const SILENT_KEYS: [(u16, &str); 19] = [
    (VK_RETURN, "\r"),
    (VK_KEYPAD_ENTER, "\u{3}"),
    (VK_TAB, "\t"),
    (VK_TAB, "\u{19}"),
    (VK_BACKSPACE, "\u{7f}"),
    (VK_ESCAPE, "\u{1b}"),
    (VK_FORWARD_DELETE, "\u{F728}"),
    (VK_UP, "\u{F700}"),
    (VK_DOWN, "\u{F701}"),
    (VK_LEFT, "\u{F702}"),
    (VK_RIGHT, "\u{F703}"),
    (VK_HOME, "\u{F729}"),
    (VK_END, "\u{F72B}"),
    (VK_PAGE_UP, "\u{F72C}"),
    (VK_PAGE_DOWN, "\u{F72D}"),
    (VK_MENU, "\u{10}"),
    (VK_MENU, "\u{F735}"),
    (VK_F1, "\u{F704}"),
    (VK_F12, "\u{F70F}"),
];

struct SpaceParent {
    id: NodeId,
    seen: Rc<RefCell<Vec<Event>>>,
    child: SecureField,
}

impl Widget for SpaceParent {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        let _ = self.child.layout(cx, max);
        Size::new(240.0, 80.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        self.seen.borrow_mut().push(ev.clone());
        match ev {
            Event::Key {
                key: Key::Space, ..
            } => Handled::Yes,
            _ => Handled::No,
        }
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let node = A11yNode::new(
            self.id,
            Role::Group,
            "Row",
            b.bounds(Size::new(240.0, 80.0)),
        );
        Some(b.with_node(node, |b| {
            let _ = b.build_child(&self.child);
        }))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.child]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.child]
    }
}

struct SecureField {
    id: NodeId,
    typed: Rc<RefCell<String>>,
}

impl Widget for SecureField {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(160.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, ev: &Event) -> Handled {
        let Event::Text(s) = ev else {
            return Handled::No;
        };
        self.typed.borrow_mut().push_str(s);
        Handled::Yes
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let size = Size::new(160.0, 32.0);
        let mut node = A11yNode::new(self.id, Role::SecureTextField, "Password", b.bounds(size));
        node.states = States::FOCUSABLE | States::EDITABLE;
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

type Log = Rc<RefCell<Vec<Event>>>;
type Typed = Rc<RefCell<String>>;

fn secure_under_space_parent() -> (App, Log, Typed) {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let typed = Rc::new(RefCell::new(String::new()));
    let field = SecureField {
        id: NodeId::next(),
        typed: typed.clone(),
    };
    let field_id = field.id;
    let parent = SpaceParent {
        id: NodeId::next(),
        seen: seen.clone(),
        child: field,
    };
    let mut app = App::new(Box::new(parent), Theme::light());
    assert!(app.set_focus(Some(field_id)).0);
    (app, seen, typed)
}

fn direct_batch(app: &App, vk: u16, flags: u64, chars: &str) -> EventBatch {
    let key = translate_key_event(vk, Some(chars), flags, true);
    match plan_key_down(&app.a11y_snapshot(), key, Some(chars)) {
        KeyDownPlan::Direct(batch) => batch,
        KeyDownPlan::Ime => panic!("expected a direct plan on secure focus"),
    }
}

#[test]
fn space_bar_types_into_secure_field_under_space_handling_parent() {
    let (mut app, seen, typed) = secure_under_space_parent();
    let presses = [
        (0, " "),
        (MOD_SHIFT, " "),
        (MOD_ALT, NO_BREAK_SPACE),
        (MOD_SHIFT | MOD_ALT, NO_BREAK_SPACE),
    ];
    for (flags, chars) in presses {
        let batch = direct_batch(&app, VK_SPACE, flags, chars);
        drive_batch(&mut app, batch);
        let release = translate_key_event(VK_SPACE, Some(" "), flags, false);
        assert_eq!(app.handle_event(release.unwrap()).0, Handled::No);
    }
    let want = format!("  {NO_BREAK_SPACE}{NO_BREAK_SPACE}");
    assert_eq!(*typed.borrow(), want);
    assert!(seen.borrow().is_empty());

    // `run_key_down` hands a Command press no characters, so its batch carries the key alone.
    let cmd_space = direct_batch(&app, VK_SPACE, MOD_CMD, "");
    drive_batch(&mut app, cmd_space);
    assert_eq!(seen.borrow().len(), 1);
    assert_eq!(*typed.borrow(), want);
}

#[test]
fn only_the_space_bar_among_named_keys_carries_text_in_a_secure_batch() {
    let (app, _, _) = secure_under_space_parent();
    for (vk, chars) in SILENT_KEYS {
        let batch = direct_batch(&app, vk, 0, chars);
        assert_eq!(batch.events.len(), 1, "key code {vk:#x}");
    }
    let space = direct_batch(&app, VK_SPACE, 0, " ");
    assert_eq!(space.events[1], Event::Text(" ".into()));
}
