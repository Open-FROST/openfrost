//! These tests verify that `App` fails closed on a secure or sealed node that no widget claims. A
//! widget claims a node when it publishes the node under its own id or one of its focus stops.
//! While an unclaimed node is published, every clipboard write drops and no widget without a node
//! takes keys.

mod unclaimed_support;

use ofw_ui::{
    A11yAction, A11yKey, App, AppEffect, Column, Event, Handled, Key, Mods, MouseButton, NodeId,
    Theme,
};
use unclaimed_support::{
    echo, field, leaky, queue_secret, seed_key, writes_clipboard, Field, Leaky, Shared,
};

/// `focused_app` puts `plain` and `secure` in a column and focuses `plain`.
fn focused_app(plain: Leaky, secure: Field) -> App {
    let plain_id = plain.id;
    let root = Column::new().push(plain).push(secure);
    let mut app = App::new(Box::new(root), Theme::light());
    assert!(app.set_focus(Some(plain_id)).0);
    app
}

#[test]
fn keyed_secure_field_cannot_write_from_its_queue() {
    let secure = field(seed_key(), false, None);
    let queued = secure.queued.clone();
    let mut app = focused_app(leaky(), secure);

    queue_secret(&queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
}

#[test]
fn keyed_secure_field_in_a_plain_group_cannot_write_through_deliver_to() {
    let secure = field(seed_key(), true, None);
    let group = secure.id;
    let mut app = focused_app(leaky(), secure);

    let (handled, fx) = app.deliver_to(group, Event::MenuCommand(1));
    assert_eq!(handled, Handled::Yes);
    assert!(!writes_clipboard(&fx));
}

#[test]
fn group_with_a_secure_part_cannot_write_on_a_pointer_event() {
    let part = Some(A11yKey::widget("seed").part("w0"));
    let secure = field(part, true, None);
    let group = secure.id;
    let mut app = focused_app(leaky(), secure);
    let bounds = app.a11y_snapshot().node(group).expect("group node").bounds;

    let press = Event::MouseDown {
        at: bounds.origin().offset(4.0, 4.0),
        button: MouseButton::Left,
        mods: Mods::NONE,
        clicks: 1,
    };
    let (handled, fx) = app.handle_event(press);
    assert_eq!(handled, Handled::Yes);
    assert!(!writes_clipboard(&fx));
}

#[test]
fn escape_skips_a_child_sealed_under_a_fresh_id() {
    let child = echo(false);
    let escapes = child.escapes.clone();
    let mut app = focused_app(leaky(), field(seed_key(), false, Some(child)));

    let fx = app.handle(Event::Key {
        key: Key::Escape,
        mods: Mods::NONE,
        down: true,
    });
    assert_eq!(escapes.get(), 0);
    assert!(!writes_clipboard(&fx));
}

#[test]
fn plain_widget_cannot_write_while_an_unclaimed_node_is_published() {
    let plain = leaky();
    let (plain_id, queued) = (plain.id, plain.queued.clone());
    let mut app = focused_app(plain, field(seed_key(), false, None));

    assert!(!writes_clipboard(&app.handle(Event::Paste("x".into()))));
    queue_secret(&queued);
    let (_, fx) = app.perform_a11y(plain_id, A11yAction::Focus, None);
    assert!(!writes_clipboard(&fx));
}

#[test]
fn plain_widget_beside_a_contract_keeping_secure_field_still_writes() {
    let plain = leaky();
    let (plain_id, queued) = (plain.id, plain.queued.clone());
    let mut app = focused_app(plain, field(None, false, Some(echo(true))));

    queue_secret(&queued);
    assert!(writes_clipboard(&app.update_root(|_, _| ())));
    let (handled, fx) = app.deliver_to(plain_id, Event::MenuCommand(1));
    assert_eq!(handled, Handled::Yes);
    assert!(writes_clipboard(&fx));
    assert!(writes_clipboard(&app.handle(Event::Paste("x".into()))));
}

/// `departed_app` hides a keyed secure field in an update. A write queued in that update still
/// drops, because the field was published before it.
fn departed_app() -> (App, NodeId, Shared<Vec<AppEffect>>) {
    let plain = leaky();
    let (plain_id, queued) = (plain.id, plain.queued.clone());
    let secure = field(seed_key(), false, None);
    let shown = secure.shown.clone();
    let mut app = focused_app(plain, secure);

    queue_secret(&queued);
    let fx = app.update_root(|_, _| shown.set(false));
    assert!(!writes_clipboard(&fx));
    (app, plain_id, queued)
}

#[test]
fn plain_widget_writes_again_once_the_unclaimed_node_has_left() {
    let (mut app, _, queued) = departed_app();
    queue_secret(&queued);
    assert!(writes_clipboard(&app.update_root(|_, _| ())));

    let (mut app, plain_id, _) = departed_app();
    let (handled, fx) = app.deliver_to(plain_id, Event::MenuCommand(1));
    assert_eq!(handled, Handled::Yes);
    assert!(writes_clipboard(&fx));
}
