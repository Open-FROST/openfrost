//! These tests verify that the id map never hands out an id twice in one build, even one that came
//! from another map. They also verify that a key whose id retired keeps every widget that holds
//! the old id on the key's new id.

mod publisher_support;
mod script_support;
mod secret_support;

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{A11yKey, App, Column, NodeId, NodeIdMap, Role, States, Theme, Widget};
use publisher_support::{
    echo, field, node, plain, queue_secret, writes_clipboard, Field, Plain, Slot, SECRET,
};
use script_support::{script, secret, secure, Script};
use secret_support::holds_secret;

fn column(widgets: Vec<Box<dyn Widget>>) -> Box<dyn Widget> {
    Box::new(widgets.into_iter().fold(Column::new(), Column::push_boxed))
}

/// `returning` mounts `cached()`, hides it for one publish so its id retires, and returns the app
/// with the id the map hands out next. An id from another map can take that number.
fn returning(cached: &dyn Fn() -> Box<dyn Widget>, id_map: NodeIdMap) -> (App, NodeId) {
    let mut app = App::with_id_map(column(vec![cached()]), Theme::light(), id_map);
    let _ = app.set_root(column(Vec::new()));
    let foreign = app.id_map().clone().id_for_key(A11yKey::widget("foreign"));
    (app, foreign)
}

fn assert_valid_without_secret(app: &App) {
    let snap = app.a11y_snapshot();
    snap.validate().expect("every node has its own id");
    assert!(!holds_secret(&snap, SECRET), "the echo left the seal");
}

#[test]
fn field_on_another_maps_id_keeps_its_echo_when_a_widget_returns() {
    let mut id_map = NodeIdMap::new();
    let raw = id_map.id_for_key(A11yKey::widget("b"));
    let cached = || -> Box<dyn Widget> {
        Box::new(Plain {
            id: raw,
            ..plain(false)
        })
    };
    let (mut app, foreign) = returning(&cached, id_map);
    let echo = NodeId::next();
    let field = script(move |b| {
        Some(b.with_node(secure(foreign, &[], b), |b| {
            b.add_leaf(secret(echo, b));
        }))
    });
    let _ = app.set_root(column(vec![Box::new(field), cached()]));
    assert_valid_without_secret(&app);
}

#[test]
fn returning_field_takes_secure_focus_beside_another_maps_id() {
    let mut id_map = NodeIdMap::new();
    let raw = id_map.id_for_key(A11yKey::widget("b"));
    let cached = || -> Box<dyn Widget> {
        Box::new(Script {
            id: raw,
            stops: vec![raw],
            ..script(move |b| Some(b.add_leaf(secure(raw, &[], b))))
        })
    };
    let (mut app, foreign) = returning(&cached, id_map);
    let group = script(move |b| {
        let mut group = node(foreign, Role::Group, b);
        group.states = States::FOCUSABLE;
        Some(b.add_leaf(group))
    });
    let _ = app.set_root(column(vec![Box::new(group), cached()]));

    assert!(app.set_focus(Some(raw)).0);
    let snap = app.a11y_snapshot();
    snap.validate().expect("every node has its own id");
    let focused = snap.focus.and_then(|id| snap.node(id)).map(|n| n.role);
    assert_eq!(focused, Some(Role::SecureTextField));
}

#[test]
fn helper_echo_owned_on_another_maps_id_stays_sealed_when_a_widget_returns() {
    let dynamic = NodeId::next();
    let cached = || -> Box<dyn Widget> {
        Box::new(Plain {
            id: dynamic,
            ..plain(false)
        })
    };
    let (mut app, foreign) = returning(&cached, NodeIdMap::new());
    let echo = NodeId::next();
    let field = script(move |b| Some(b.add_leaf(secure(foreign, &[echo], b))));
    let helper = Script {
        id: echo,
        ..script(move |b| Some(b.add_leaf(secret(echo, b))))
    };
    let queued = helper.queued.clone();
    let widgets: Vec<Box<dyn Widget>> = vec![Box::new(field), Box::new(helper), cached()];
    let _ = app.set_root(column(widgets));
    assert_valid_without_secret(&app);
    queue_secret(&queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
}

#[test]
fn field_child_on_another_maps_id_stays_sealed_when_a_dynamic_widget_returns() {
    let dynamic = NodeId::next();
    let cached = || -> Box<dyn Widget> {
        Box::new(Plain {
            id: dynamic,
            ..plain(false)
        })
    };
    let (mut app, foreign) = returning(&cached, NodeIdMap::new());
    let child = echo(false);
    let node = child.node;
    let secure = Field {
        child: Some(child),
        ..field(Slot::Id(foreign))
    };
    let _ = app.set_root(column(vec![Box::new(secure), cached()]));
    let snap = app.a11y_snapshot();
    snap.validate().expect("every node has its own id");
    assert!(
        snap.node(node).is_none(),
        "the field's child stayed published"
    );
}

/// `Reveal` tells whether the password shows, and whether it shows as plain text.
#[derive(Clone, Copy)]
enum Reveal {
    Hidden,
    Plain,
    Masked,
}

#[test]
fn echo_built_through_a_retired_key_stays_owned_by_the_id_it_had() {
    echo_after_hides(1);
}

#[test]
fn echo_built_through_a_key_hidden_twice_stays_owned_by_the_id_it_had() {
    echo_after_hides(2);
}

/// `echoing` publishes a field that owns `raw` while `reveal` shows it, and an echo that builds
/// through `key`.
fn echoing(key: A11yKey, raw: NodeId, reveal: Rc<Cell<Reveal>>) -> Script {
    let field = NodeId::next();
    script(move |b| {
        let role = match reveal.get() {
            Reveal::Hidden => return None,
            Reveal::Plain => Role::TextField,
            Reveal::Masked => Role::SecureTextField,
        };
        let mut node = secure(field, &[raw], b);
        node.role = role;
        let id = b.add_leaf(node);
        let echo = b.id_for_key(key.clone());
        b.add_leaf(secret(echo, b));
        Some(id)
    })
}

/// `echo_after_hides` shows a password as plain text and hides it `hides` times, then shows it
/// masked. The field owns the echo's first id, and the echo builds through its key each time.
fn echo_after_hides(hides: usize) {
    let key = A11yKey::widget("echo");
    let mut id_map = NodeIdMap::new();
    let raw = id_map.id_for_key(key.clone());
    let reveal = Rc::new(Cell::new(Reveal::Plain));
    let echoing = echoing(key, raw, reveal.clone());
    let mut app = App::with_id_map(column(vec![Box::new(echoing)]), Theme::light(), id_map);
    for shown in 1..=hides {
        reveal.set(Reveal::Hidden);
        let _ = app.update_root(|_, _| ());
        assert!(app.id_map().is_retired(raw));
        if shown < hides {
            reveal.set(Reveal::Plain);
            let _ = app.update_root(|_, _| ());
        }
    }
    reveal.set(Reveal::Masked);
    let _ = app.update_root(|_, _| ());
    assert_valid_without_secret(&app);
}
