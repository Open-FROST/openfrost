#![forbid(unsafe_code)]

//! A dialog offers its heading when its sheet holds no stop of the focus order. A wrapper that
//! declares the stop of a secure field it places, with no node of its own, is secure and takes no
//! keys, and the seal removes a stop published under a secure field. Either way the order holds no
//! stop of the content, so the heading takes focus, also when the dialog reopens before the bridge
//! releases its old nodes.

use std::any::Any;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, App, Button, Dialog, Event,
    EventCx, Handled, LayoutCx, NodeId, NodeIdMap, PaintCx, Role, SecureTextField, Size, States,
    Theme, Widget,
};

const TITLE: &str = "Unlock";

/// `Wrap` places a secure field and declares the field's stop, with no node of its own.
struct Wrap {
    id: NodeId,
    field: SecureTextField,
}

/// `SecureHost` publishes a secure field node and places a button below it, which the seal removes.
struct SecureHost {
    id: NodeId,
    inner: Button,
}

macro_rules! leaf_parts {
    () => {
        fn paint(&self, _cx: &mut PaintCx) {}
        fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
            Handled::No
        }
        fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
            A11yResult::Unsupported
        }
    };
}

impl Widget for Wrap {
    leaf_parts!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.field.layout(cx, max)
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        vec![self.field.id()]
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(&self.field)
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.field]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.field]
    }
}

impl Widget for SecureHost {
    leaf_parts!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.inner.layout(cx, max)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let field = A11yNode::new(self.id, Role::SecureTextField, "PIN", b.bounds(Size::ZERO));
        Some(b.with_node(field, |b| {
            let _ = b.build_child(&self.inner);
        }))
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.inner]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.inner]
    }
}

fn dlg(r: &mut dyn Widget) -> &mut Dialog {
    (r as &mut dyn Any).downcast_mut::<Dialog>().unwrap()
}

fn id(ids: &mut NodeIdMap, k: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(k))
}

fn wrapped_field(ids: &mut NodeIdMap) -> Wrap {
    Wrap {
        id: id(ids, "wrap"),
        field: SecureTextField::new(32).with_id(id(ids, "pw")),
    }
}

/// `open_dialog` opens a dialog around `content` under `heading`.
fn open_dialog(content: impl Widget + 'static, heading: NodeId) -> Box<Dialog> {
    let mut dlg = Dialog::new(Button::new("BG"), content)
        .heading_id(heading)
        .title(TITLE);
    let _ = dlg.open_from(None);
    Box::new(dlg)
}

/// `dialog_app` shows a dialog around `content` under a keyed heading.
fn dialog_app(content: impl Widget + 'static, mut ids: NodeIdMap) -> App {
    let dlg = open_dialog(content, id(&mut ids, "head"));
    let mut app = App::with_id_map(dlg, Theme::light(), ids);
    app.resize(Size::new(400.0, 260.0), 1.0);
    app
}

/// `assert_heading_focused` checks that the published heading is a focus stop and holds focus.
fn assert_heading_focused(app: &App, when: &str) {
    assert!(!app.is_locked(), "{when}: the window locked");
    let snap = app.a11y_snapshot();
    let heading = snap
        .nodes
        .iter()
        .find(|n| n.role == Role::Heading && n.name == TITLE);
    let heading = heading.expect("published heading");
    let focusable = heading.states.contains(States::FOCUSABLE);
    assert!(
        focusable,
        "{when}: the heading stayed out of the focus order"
    );
    assert_eq!(
        app.focus(),
        Some(heading.id),
        "{when}: the dialog has no focus"
    );
}

#[test]
fn dialog_heading_takes_focus_when_a_nodeless_wrapper_declares_its_secure_field() {
    let mut ids = NodeIdMap::new();
    let content = wrapped_field(&mut ids);
    let app = dialog_app(content, ids);
    assert_heading_focused(&app, "first open");
}

#[test]
fn dialog_heading_takes_focus_when_the_dialog_reopens_before_the_bridge_releases() {
    let mut ids = NodeIdMap::new();
    let content = wrapped_field(&mut ids);
    let mut app = dialog_app(content, ids);
    let _ = app.update_root(|r, _| {
        let _ = dlg(r).close();
    });
    let _ = app.update_root(|r, _| {
        let _ = dlg(r).open_from(None);
    });
    assert_heading_focused(&app, "reopened before release");
}

#[test]
fn dialog_heading_takes_focus_when_the_seal_removes_the_contents_only_stop() {
    let mut ids = NodeIdMap::new();
    let content = SecureHost {
        id: id(&mut ids, "host"),
        inner: Button::new("Inner").with_id(id(&mut ids, "inner")),
    };
    let app = dialog_app(content, ids);
    assert_heading_focused(&app, "sealed stop");
}

#[test]
fn dialog_heading_takes_focus_when_the_field_returns_on_a_retired_id() {
    let mut ids = NodeIdMap::new();
    let (wrap, pw, head) = (
        id(&mut ids, "wrap"),
        id(&mut ids, "pw"),
        id(&mut ids, "head"),
    );
    let wrapped = || Wrap {
        id: wrap,
        field: SecureTextField::new(32).with_id(pw),
    };
    let mut app = dialog_app(wrapped(), ids);
    let _ = app.set_root(Box::new(Button::new("Temp")));
    let _ = app.set_root(open_dialog(wrapped(), head));
    assert_heading_focused(&app, "field back on a retired id");
}
