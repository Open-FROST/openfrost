//! These tests verify that a locked window keeps secure input on. The lock clears focus, so the
//! host must still keep keys away from the input method and event taps while it lasts.

use std::cell::Cell;
use std::rc::Rc;

use ofw_mac::effects::is_secure_focus;
use ofw_mac::secure::{plan_key_down, CarbonHost, KeyDownPlan, SecureInputState, CARBON_NO_ERR};
use ofw_mac::text_input::{sync_focus_state, ImeState};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, Column, Event, EventCx, Handled,
    Key, LayoutCx, Mods, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};

const FIELD_SIZE: Size = Size::new(140.0, 32.0);

/// `Field` is a focusable widget under `id` that publishes a text field with `role` under `node`.
/// It publishes nothing while `shown` is false.
struct Field {
    id: NodeId,
    node: NodeId,
    role: Role,
    shown: Rc<Cell<bool>>,
}

impl Widget for Field {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        FIELD_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        if !self.shown.get() {
            return None;
        }
        let mut node = A11yNode::new(self.node, self.role, "Field", b.bounds(FIELD_SIZE));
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

/// `Carbon` counts the calls that turn secure event input on and off.
#[derive(Default)]
struct Carbon {
    enables: usize,
    disables: usize,
}

impl CarbonHost for Carbon {
    fn enable_secure_input(&mut self) -> i32 {
        self.enables += 1;
        CARBON_NO_ERR
    }
    fn disable_secure_input(&mut self) -> i32 {
        self.disables += 1;
        CARBON_NO_ERR
    }
}

/// `Host` holds an app with a secure field, a plain field, and another widget's node on the secure
/// field's id that shows while `copy` holds. It syncs secure input the way the AppKit host does.
struct Host {
    app: App,
    ime: ImeState,
    secure: SecureInputState,
    carbon: Carbon,
    copy: Rc<Cell<bool>>,
}

impl Host {
    fn new(secure_id: NodeId, plain_id: NodeId) -> Host {
        let copy = Rc::new(Cell::new(false));
        let shown = Rc::new(Cell::new(true));
        let field = |id, node, role, shown: &Rc<Cell<bool>>| Field {
            id,
            node,
            role,
            shown: shown.clone(),
        };
        let root = Column::new()
            .push(field(secure_id, secure_id, Role::SecureTextField, &shown))
            .push(field(plain_id, plain_id, Role::TextField, &shown))
            .push(field(NodeId::next(), secure_id, Role::Text, &copy));
        let mut secure = SecureInputState::new();
        secure.set_window_key(true);
        let app = App::new(Box::new(root), Theme::light());
        let (ime, carbon) = (ImeState::new(), Carbon::default());
        Host {
            app,
            ime,
            secure,
            carbon,
            copy,
        }
    }

    /// `sync` syncs secure input to the published snapshot and reconciles it with Carbon.
    fn sync(&mut self) {
        let mut effects = Vec::new();
        let _ = sync_focus_state(&mut self.app, &mut self.ime, &mut self.secure, &mut effects);
        self.secure.reconcile(&mut self.carbon);
    }

    /// `show_copy` shows or hides the copy of the secure field's id, then syncs.
    fn show_copy(&mut self, shown: bool) {
        self.copy.set(shown);
        let _ = self.app.update_root(|_, _| ());
        self.sync();
    }
}

/// `typed_key` is the press of the `a` key.
fn typed_key() -> Option<Event> {
    Some(Event::Key {
        key: Key::Char('a'),
        mods: Mods::NONE,
        down: true,
    })
}

#[test]
fn locked_window_keeps_secure_input_on_until_plain_focus_returns() {
    let (secure_id, plain_id) = (NodeId::next(), NodeId::next());
    let mut host = Host::new(secure_id, plain_id);
    assert!(host.app.set_focus(Some(secure_id)).0);
    host.sync();
    assert_eq!((host.carbon.enables, host.carbon.disables), (1, 0));

    host.show_copy(true);
    assert!(host.app.is_locked(), "the duplicate didn't lock the window");
    let snap = host.app.a11y_snapshot();
    assert!(is_secure_focus(&snap), "the lock turned secure focus off");
    let plan = plan_key_down(&snap, typed_key(), Some("a"));
    assert!(
        !matches!(plan, KeyDownPlan::Ime),
        "a key went to the input method"
    );
    assert_eq!(host.carbon.disables, 0, "the lock turned secure input off");

    host.show_copy(false);
    assert!(!host.app.is_locked());
    assert!(host.app.set_focus(Some(plain_id)).0);
    host.sync();
    assert!(!is_secure_focus(&host.app.a11y_snapshot()));
    assert_eq!((host.carbon.enables, host.carbon.disables), (1, 1));
}
