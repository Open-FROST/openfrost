//! These tests verify that the clipboard guard and the keyboard gate find the widget that built a
//! secure field, whatever id the widget published the field under. A plain widget beside it keeps
//! writing.

mod publisher_support;

use ofw_ui::{
    A11yAction, A11yKey, App, AppEffect, Column, Event, Handled, Mods, MouseButton, NodeId, Theme,
    Widget,
};
use publisher_support::{
    echo, escape, field, plain, queue_secret, seed_key, writes_clipboard, Field, Shared, Slot,
};

/// `focused_app` puts `widgets` in a column and focuses `focus`.
fn focused_app(widgets: Vec<Box<dyn Widget>>, focus: NodeId) -> App {
    let root = widgets.into_iter().fold(Column::new(), Column::push_boxed);
    let mut app = App::new(Box::new(root), Theme::light());
    assert!(app.set_focus(Some(focus)).0);
    app
}

/// `beside` puts a quiet focused plain field before `secure`.
fn beside(secure: Field) -> App {
    let quiet = plain(false);
    let focus = quiet.id;
    focused_app(vec![Box::new(quiet), Box::new(secure)], focus)
}

#[test]
fn keyed_secure_field_cannot_write_from_its_queue() {
    let secure = field(Slot::Key(seed_key()));
    let queued = secure.queued.clone();
    let mut app = beside(secure);

    queue_secret(&queued);
    assert!(!writes_clipboard(&app.update_root(|_, _| ())));
}

#[test]
fn keyed_secure_field_in_a_plain_group_cannot_write_through_deliver_to() {
    let secure = Field {
        group: true,
        ..field(Slot::Key(seed_key()))
    };
    let group = secure.id;
    let mut app = beside(secure);

    let (handled, fx) = app.deliver_to(group, Event::MenuCommand(1));
    assert_eq!(handled, Handled::Yes);
    assert!(!writes_clipboard(&fx));
}

#[test]
fn group_with_a_secure_part_cannot_write_on_a_pointer_event() {
    let part = A11yKey::widget("seed").part("w0");
    let secure = Field {
        group: true,
        ..field(Slot::Key(part))
    };
    let group = secure.id;
    let mut app = beside(secure);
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
fn escape_reaches_a_keyed_field_but_skips_its_child_sealed_under_a_fresh_id() {
    let child = echo(false);
    let escapes = child.escapes.clone();
    let secure = Field {
        child: Some(child),
        ..field(Slot::Key(seed_key()))
    };
    let events = secure.events.clone();
    let mut app = beside(secure);

    assert!(!writes_clipboard(&app.handle(escape())));
    // The field publishes the secure node, so it takes Escape. Its write still drops.
    assert_eq!((escapes.get(), events.get()), (0, 1));
}

#[test]
fn plain_widget_beside_a_contract_keeping_secure_field_still_writes() {
    let leaky = plain(true);
    let (plain_id, queued) = (leaky.id, leaky.queued.clone());
    let secure = Field {
        child: Some(echo(true)),
        ..field(Slot::Own)
    };
    let mut app = focused_app(vec![Box::new(leaky), Box::new(secure)], plain_id);
    assert_plain_writes(&mut app, plain_id, &queued);
}

#[test]
fn plain_sibling_of_a_keyed_secure_field_in_a_nested_column_still_writes() {
    let leaky = plain(true);
    let (plain_id, queued) = (leaky.id, leaky.queued.clone());
    let inner = Column::new().push(leaky).push(field(Slot::Key(seed_key())));
    let mut app = focused_app(vec![Box::new(inner)], plain_id);
    assert_plain_writes(&mut app, plain_id, &queued);
}

/// `assert_plain_writes` checks that the plain field `id` writes through its queue, a targeted
/// delivery, a focused paste and an accessibility action's drain.
fn assert_plain_writes(app: &mut App, id: NodeId, queued: &Shared<Vec<AppEffect>>) {
    queue_secret(queued);
    assert!(writes_clipboard(&app.update_root(|_, _| ())));
    let (handled, fx) = app.deliver_to(id, Event::MenuCommand(1));
    assert_eq!(handled, Handled::Yes);
    assert!(writes_clipboard(&fx));
    assert!(writes_clipboard(&app.handle(Event::Paste("x".into()))));
    queue_secret(queued);
    assert!(writes_clipboard(
        &app.perform_a11y(id, A11yAction::Focus, None).1
    ));
}

#[test]
fn keyed_secure_field_writes_again_once_its_node_has_left() {
    let secure = field(Slot::Key(seed_key()));
    let (shown, queued) = (secure.shown.clone(), secure.queued.clone());
    let mut app = beside(secure);

    queue_secret(&queued);
    let fx = app.update_root(|_, _| shown.set(false));
    assert!(!writes_clipboard(&fx));
    queue_secret(&queued);
    assert!(writes_clipboard(&app.update_root(|_, _| ())));
}
