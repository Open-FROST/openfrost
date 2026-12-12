use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, App, Button, Column, Event,
    EventCx, Handled, LayoutCx, NodeId, NodeIdMap, PaintCx, Point, Rect, Role, SecureTextField,
    Size, States, Theme, Widget,
};

fn assert_wiped_empty(ev: &Event) {
    match ev {
        Event::Text(s) | Event::Paste(s) | Event::ImeCommit(s) => {
            assert!(s.is_empty() && s.capacity() == 0, "buffer not wiped");
        }
        Event::ImePreedit { text, caret } => {
            assert!(text.is_empty() && text.capacity() == 0 && *caret == 0);
        }
        Event::ImeReplace { text, .. } => {
            assert!(text.is_empty() && text.capacity() == 0);
        }
        other => panic!("unexpected variant {other:?}"),
    }
}

#[test]
fn unhandled_text_events_wipe_on_screens_containing_secure_field() {
    let mut ids = NodeIdMap::new();
    let (btn_id, pw_id) = (
        ids.id_for_key(A11yKey::widget("unlock")),
        ids.id_for_key(A11yKey::widget("pw")),
    );
    let root = Column::new()
        .push(
            SecureTextField::new(32)
                .with_id(pw_id)
                .with_name("Password"),
        )
        .push(Button::new("Unlock").with_id(btn_id));
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    let _ = app.set_focus(Some(btn_id));
    for mut ev in [
        Event::Text("secret1".into()),
        Event::Paste("secret2".into()),
        Event::ImeCommit("secret3".into()),
    ] {
        assert_eq!(app.handle_event_mut(&mut ev).0, Handled::No);
        assert_wiped_empty(&ev);
    }
    let _ = app.set_focus(None);
    let mut ev = Event::Text("unfocused-secret".into());
    assert_eq!(app.handle_event_mut(&mut ev).0, Handled::No);
    assert_wiped_empty(&ev);
}

#[test]
fn deliver_to_mut_wipes_on_disabled_and_retired_alias_secure_field() {
    let mut ids = NodeIdMap::new();
    let pw_id = ids.id_for_key(A11yKey::widget("pw-dis"));
    let field = SecureTextField::new(32)
        .with_id(pw_id)
        .with_name("Password")
        .disabled(true);
    let mut app = App::with_id_map(Box::new(field), Theme::light(), ids);
    let mut ev = Event::Paste("disabled-secret".into());
    assert_eq!(app.deliver_to_mut(pw_id, &mut ev).0, Handled::No);
    assert_wiped_empty(&ev);

    // Swap root away and back with the same widget id so `pw_id` retires to a fresh live alias.
    let _ = app.set_root(Box::new(Button::new("Temp")));
    let _ = app.set_root(Box::new(SecureTextField::new(32).with_id(pw_id)));
    let live = app
        .a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.role == Role::SecureTextField)
        .map(|n| n.id);
    assert_ne!(live, Some(pw_id));
    let mut ev_alias = Event::Text("retired-alias-secret".into());
    assert_eq!(app.deliver_to_mut(pw_id, &mut ev_alias).0, Handled::No);
    assert_wiped_empty(&ev_alias);
}

struct PtrSpy {
    id: NodeId,
    seen_ptr: Rc<Cell<usize>>,
}

impl Widget for PtrSpy {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _: &mut LayoutCx, max: Size) -> Size {
        Size::new(max.w.min(100.0), 32.0)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if let Event::Text(text) = ev {
            self.seen_ptr.set(text.as_ptr() as usize);
            cx.wipe_event(self);
            return Handled::Yes;
        }
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::Button,
            "Spy",
            builder.bounds(Size::new(100.0, 32.0)),
        );
        node.states.insert(States::FOCUSABLE);
        Some(builder.add_leaf(node))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

struct ForwardingHost {
    id: NodeId,
    child: PtrSpy,
}

impl Widget for ForwardingHost {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.child.layout(cx, max)
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(Rect::new(10.0, 10.0, 100.0, 32.0), &self.child);
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        cx.dispatch_child(Rect::new(10.0, 10.0, 100.0, 32.0), &mut self.child, ev)
    }
    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        builder.with_origin(Point::new(10.0, 10.0), |b| {
            b.build_child(&self.child);
        });
        None
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.child]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.child]
    }
}

#[test]
fn dispatch_child_passes_text_event_by_reference_without_cloning() {
    let seen = Rc::new(Cell::new(0usize));
    let mut ids = NodeIdMap::new();
    let host_id = ids.id_for_key(A11yKey::widget("host"));
    let spy_id = ids.id_for_key(A11yKey::widget("spy"));
    let root = ForwardingHost {
        id: host_id,
        child: PtrSpy {
            id: spy_id,
            seen_ptr: seen.clone(),
        },
    };
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    let _ = app.set_focus(None);

    let payload = String::from("no-clone-secret");
    let orig_ptr = payload.as_ptr() as usize;
    let mut ev = Event::Text(payload);
    let (handled, _) = app.handle_event_mut(&mut ev);
    assert_eq!(handled, Handled::Yes);
    assert_eq!(seen.get(), orig_ptr, "dispatch_child must not clone text");
    assert_wiped_empty(&ev);
}

#[test]
fn deliver_to_opener_mut_wipes_on_wipe_request_and_refusal() {
    let seen = Rc::new(Cell::new(0usize));
    let mut ids = NodeIdMap::new();
    let spy_id = ids.id_for_key(A11yKey::widget("opener"));
    let root = PtrSpy {
        id: spy_id,
        seen_ptr: seen,
    };
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);

    let mut ev = Event::Text("opener-secret".into());
    let (h, _) = app.deliver_to_opener_mut(spy_id, &mut ev);
    assert_eq!(h, Handled::Yes);
    assert_wiped_empty(&ev);

    // Refused delivery to a disabled secure field opener also wipes.
    let mut ids2 = NodeIdMap::new();
    let pw_id = ids2.id_for_key(A11yKey::widget("pw-open"));
    let pw = SecureTextField::new(16)
        .with_id(pw_id)
        .with_name("PIN")
        .disabled(true);
    let mut app2 = App::with_id_map(Box::new(pw), Theme::light(), ids2);
    let mut ev2 = Event::Paste("refused-opener".into());
    let (h2, _) = app2.deliver_to_opener_mut(pw_id, &mut ev2);
    assert_eq!(h2, Handled::No);
    assert_wiped_empty(&ev2);
}
