//! These tests verify Carbon `OSStatus` retries, nested reconciles and panic recovery.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_mac::effects::is_secure_focus;
use ofw_mac::secure::{
    catch_host_panic, reconcile_loop, CarbonHost, RecoveryHost, SecureInputState, CARBON_NO_ERR,
};
use ofw_mac::text_input::{ImeState, Utf16Range};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, AppEffect, Column, Event,
    EventCx, Handled, Key, LayoutCx, Mods, NodeId, PaintCx, Role, Size, States, Theme, Widget,
};

struct FlakyCarbon {
    count: i32,
    next_enable_status: i32,
    next_disable_status: i32,
}

impl FlakyCarbon {
    fn new() -> FlakyCarbon {
        FlakyCarbon {
            count: 0,
            next_enable_status: CARBON_NO_ERR,
            next_disable_status: CARBON_NO_ERR,
        }
    }
}

impl CarbonHost for FlakyCarbon {
    fn enable_secure_input(&mut self) -> i32 {
        let status = std::mem::replace(&mut self.next_enable_status, CARBON_NO_ERR);
        if status == CARBON_NO_ERR {
            self.count += 1;
            assert!((0..=1).contains(&self.count));
        }
        status
    }

    fn disable_secure_input(&mut self) -> i32 {
        let status = std::mem::replace(&mut self.next_disable_status, CARBON_NO_ERR);
        if status == CARBON_NO_ERR {
            self.count -= 1;
            assert!((0..=1).contains(&self.count));
        }
        status
    }
}

#[test]
fn failed_carbon_enable_and_disable_are_retried_on_next_event() {
    let mut state = SecureInputState::new();
    let mut carbon = FlakyCarbon::new();
    state.set_window_key(true);
    state.set_secure_focus(true);

    carbon.next_enable_status = -50;
    state.reconcile(&mut carbon);
    assert!(!state.is_enabled() && carbon.count == 0);

    state.reconcile(&mut carbon);
    assert!(state.is_enabled() && carbon.count == 1);

    state.set_secure_focus(false);
    carbon.next_disable_status = -50;
    state.reconcile(&mut carbon);
    assert!(state.is_enabled() && carbon.count == 1);

    state.reconcile(&mut carbon);
    assert!(!state.is_enabled() && carbon.count == 0);
}

struct ReentrantCarbon {
    shared: Rc<RefCell<SecureInputState>>,
    count: i32,
    flip_focus_on_enable: bool,
}

impl CarbonHost for ReentrantCarbon {
    fn enable_secure_input(&mut self) -> i32 {
        self.count += 1;
        if std::mem::take(&mut self.flip_focus_on_enable) {
            self.shared.borrow_mut().set_secure_focus(false);
            let mut inner = FlakyCarbon::new();
            reconcile_loop(|f| f(&mut self.shared.borrow_mut()), &mut inner);
            assert_eq!(inner.count, 0);
        }
        CARBON_NO_ERR
    }

    fn disable_secure_input(&mut self) -> i32 {
        self.count -= 1;
        CARBON_NO_ERR
    }
}

#[test]
fn nested_reconcile_inside_outer_reconcile_settles_to_latest_state() {
    let shared = Rc::new(RefCell::new(SecureInputState::new()));
    shared.borrow_mut().set_window_key(true);
    shared.borrow_mut().set_secure_focus(true);
    let mut carbon = ReentrantCarbon {
        shared: shared.clone(),
        count: 0,
        flip_focus_on_enable: true,
    };
    reconcile_loop(|f| f(&mut shared.borrow_mut()), &mut carbon);
    assert!(!shared.borrow().is_enabled());
    assert_eq!(carbon.count, 0);
}

struct PanicField {
    id: NodeId,
    role: Role,
    panic_next: Rc<RefCell<bool>>,
}

impl Widget for PanicField {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(100.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            self.role,
            "Field",
            b.bounds(Size::new(100.0, 32.0)),
        );
        node.states = States::FOCUSABLE | States::EDITABLE;
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn take_effects(&mut self) -> Vec<AppEffect> {
        assert!(!std::mem::take(&mut *self.panic_next.borrow_mut()), "boom");
        Vec::new()
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

struct FakeRecoveryHost {
    app: App,
    ime: ImeState,
    secure: SecureInputState,
    carbon: FlakyCarbon,
    discards: usize,
}

impl CarbonHost for FakeRecoveryHost {
    fn enable_secure_input(&mut self) -> i32 {
        self.carbon.enable_secure_input()
    }
    fn disable_secure_input(&mut self) -> i32 {
        self.carbon.disable_secure_input()
    }
}

impl RecoveryHost for FakeRecoveryHost {
    fn republish_and_clear_ime(&mut self) {
        self.app.republish();
        let _ = self.ime.clear_composition();
        self.ime.reset_key_down();
        let sec = is_secure_focus(&self.app.a11y_snapshot());
        self.secure.set_secure_focus(sec);
    }
    fn with_secure_state(&mut self, f: &mut dyn FnMut(&mut SecureInputState)) {
        f(&mut self.secure);
    }
    fn discard_input_context(&mut self) {
        self.discards += 1;
    }
}

fn build_panic_host() -> (FakeRecoveryHost, NodeId, NodeId, Rc<RefCell<bool>>) {
    let (plain_id, sec_id) = (NodeId::next(), NodeId::next());
    let panic_next = Rc::new(RefCell::new(false));
    let plain = PanicField {
        id: plain_id,
        role: Role::TextField,
        panic_next: panic_next.clone(),
    };
    let sec = PanicField {
        id: sec_id,
        role: Role::SecureTextField,
        panic_next: Rc::new(RefCell::new(false)),
    };
    let app = App::new(
        Box::new(Column::new().push(plain).push(sec)),
        Theme::light(),
    );
    let mut secure = SecureInputState::new();
    secure.set_window_key(true);
    let host = FakeRecoveryHost {
        app,
        ime: ImeState::new(),
        secure,
        carbon: FlakyCarbon::new(),
        discards: 0,
    };
    (host, plain_id, sec_id, panic_next)
}

fn press_tab_panicking(host: &mut FakeRecoveryHost, panic_next: &Rc<RefCell<bool>>) {
    *panic_next.borrow_mut() = true;
    let tab = Event::Key {
        key: Key::Tab,
        mods: Mods::NONE,
        down: true,
    };
    catch_host_panic((), host, |h| {
        let _ = h.app.handle(tab);
    });
}

#[test]
fn panic_during_focus_change_recovers_snapshot_ime_and_secure_input() {
    let (mut host, plain_id, sec_id, panic_next) = build_panic_host();
    assert!(host.app.set_focus(Some(plain_id)).0);
    let snap = host.app.a11y_snapshot();
    let _ = host.ime.set_marked_text(
        &snap,
        "ni".into(),
        Utf16Range::new(2, 0),
        Utf16Range::NOT_FOUND,
    );

    press_tab_panicking(&mut host, &panic_next);
    assert_eq!(host.app.a11y_snapshot().focus, Some(sec_id));
    assert!(!host.ime.has_marked_text() && host.discards == 1);
    assert!(host.secure.is_enabled() && host.carbon.count == 1);

    press_tab_panicking(&mut host, &panic_next);
    assert_eq!(host.app.a11y_snapshot().focus, Some(plain_id));
    assert!(!host.secure.is_enabled() && host.carbon.count == 0);
}
