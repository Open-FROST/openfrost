//! Behavioral proofs for callback precedence and locked entry.
use super::{publish::Change, App};
use crate::app_focus::{Explicit, Intents, Queued, TabMove, Turn};
use crate::{A11yAction, A11yEvent::*, Button, Column, Dialog, NodeId, Theme, Widget};
use std::any::Any;

fn check(app: &mut App, expected: Option<NodeId>, events: &[crate::A11yEvent]) {
    assert_eq!(app.focus(), expected);
    let snap = app.a11y_snapshot();
    assert_eq!(snap.focus, expected);
    snap.validate().unwrap();
    assert_eq!(app.take_a11y_events(), events);
}

/// S-009. A rejected explicit request must leave the earlier callback in play.
#[test]
fn invalid_explicit_falls_through_before_restoration() {
    let (op, target, sheet, heading, ok) = (
        NodeId::next(),
        NodeId::next(),
        NodeId::next(),
        NodeId::next(),
        NodeId::next(),
    );
    let bg = Column::new()
        .push(Button::new("Open").with_id(op))
        .push(Button::new("Other").with_id(target));
    let mut d = Dialog::new(bg, Button::new("OK").with_id(ok))
        .sheet_id(sheet)
        .heading_id(heading)
        .on_cancel(move |w, cx| {
            cx.request_focus(w, Some(target));
            cx.request_focus(w, Some(NodeId::next()));
        });
    let _ = d.open_from(Some(op));
    let mut app = App::new(Box::new(d), Theme::light());
    let _ = app.perform_a11y(sheet, A11yAction::Cancel, None);
    let mut events = vec![Destroyed(sheet), Destroyed(heading), Destroyed(ok)];
    events.extend([StateChanged(op), StateChanged(target), FocusChanged(target)]);
    check(&mut app, Some(target), &events);
}

#[test]
fn entry_survives_initial_lock() {
    let button = Button::new("Open");
    let id = button.id();
    let mut d = Dialog::new(button, Button::new("OK").with_id(id));
    let _ = d.open_from(None);
    let mut app = App::new(Box::new(d), Theme::light());
    assert!(app.is_locked());
    check(&mut app, None, &[]);
    let bg = NodeId::next();
    let _ = app.update_root(|root, _| {
        let d = (root as &mut dyn std::any::Any)
            .downcast_mut::<Dialog>()
            .unwrap();
        let b = (d.background_mut() as &mut dyn std::any::Any)
            .downcast_mut::<Button>()
            .unwrap();
        *b = Button::new("Open").with_id(bg);
    });
    assert!(!app.is_locked());
    let mut events: Vec<_> = app
        .a11y_snapshot()
        .nodes
        .iter()
        .skip(1)
        .map(|n| Created(n.id))
        .collect();
    events.push(FocusChanged(id));
    check(&mut app, Some(id), &events);
}

#[test]
fn explicit_clear_lasts_only_inside_the_same_modal() {
    let button = Button::new("Stop");
    let a = button.id();
    let mut d = Dialog::new(Button::new("Open"), button);
    let _ = d.open_from(None);
    let mut app = App::new(Box::new(d), Theme::light());
    let root = app.a11y_snapshot().root;
    assert!(app.set_focus(None).0);
    assert!(app.history.explicit_clear);
    check(&mut app, None, &[StateChanged(a), FocusChanged(root)]);
    let _ = app.update_root(|_, _| {});
    check(&mut app, None, &[]);
    assert!(app.set_focus(Some(a)).0);
    check(&mut app, Some(a), &[FocusChanged(a)]);
    assert!(!app.history.explicit_clear);
}

fn publish(app: &mut App, intents: Intents) {
    let _ = app.publish(Change::focus(intents));
}

fn screen() -> (App, [NodeId; 4]) {
    let ids = std::array::from_fn(|_| NodeId::next());
    let stops = ids.iter().fold(Column::new(), |c, &id| {
        c.push(Button::new("Stop").with_id(id))
    });
    let mut d = Dialog::new(Button::new("Open"), stops);
    let _ = d.open_from(None);
    (App::new(Box::new(d), Theme::light()), ids)
}

fn post_from_sheet(app: &App, id: NodeId) -> Queued {
    let root = app.root();
    let sheet = root.children()[1];
    Queued {
        stack: vec![root.id(), sheet.id()],
        slots: vec![1],
        intent: Explicit(Some(id)),
    }
}

/// S-009. Each tier wins until its last eligible request goes away.
#[test]
fn explicit_order_and_fallthrough() {
    let (mut app, [a, b, c, d]) = screen();
    let invalid = Explicit(Some(NodeId::next()));
    let mut intents = Intents {
        direct: Some(Explicit(Some(c))),
        callbacks: vec![Explicit(Some(a)), invalid],
        tab: Some(TabMove { backwards: false }),
        pre: vec![Explicit(Some(c))],
        post: vec![post_from_sheet(&app, d)],
    };
    publish(&mut app, intents.clone());
    check(&mut app, Some(c), &[StateChanged(a), FocusChanged(c)]);
    intents.direct = None;
    publish(&mut app, intents.clone());
    check(&mut app, Some(a), &[StateChanged(c), FocusChanged(a)]);
    intents.callbacks = vec![invalid];
    publish(&mut app, intents.clone());
    check(&mut app, Some(c), &[StateChanged(a), FocusChanged(c)]);
    intents.pre.clear();
    intents.tab = Some(TabMove { backwards: true });
    publish(&mut app, intents.clone());
    check(&mut app, Some(b), &[StateChanged(c), FocusChanged(b)]);
    intents.tab = None;
    publish(&mut app, intents);
    check(&mut app, Some(d), &[StateChanged(b), FocusChanged(d)]);
}

fn dialog(app: &App) -> &Dialog {
    (app.root() as &dyn Any).downcast_ref().unwrap()
}

/// S-001. The pending entry survives a covered publish.
#[test]
fn only_the_upper_sheet_consumes_initial_focus() {
    let mut lower = Dialog::new(Button::new("Open"), Button::new("Under"));
    let _ = lower.open_from(None);
    let button = Button::new("Top");
    let stop = button.id();
    let mut upper = Dialog::new(lower, button);
    let _ = upper.open_from(None);
    let mut app = App::new(Box::new(upper), Theme::light());
    check(&mut app, Some(stop), &[]);
    let upper = dialog(&app);
    let lower = (upper.background() as &dyn Any)
        .downcast_ref::<Dialog>()
        .unwrap();
    assert!(lower.needs_initial_focus());
    assert!(!upper.needs_initial_focus());
}

/// S-002. A locked publish drops even a direct clear without spending the new entry.
#[test]
fn locked_turn_retains_the_last_opening_and_the_entry_flag() {
    let (mut app, [a, ..]) = screen();
    let stack = app.history.prev_modals.clone();
    let old = app.a11y_snapshot();
    let mut events: Vec<_> = old.nodes.iter().skip(1).map(|n| Destroyed(n.id)).collect();
    events.push(FocusChanged(old.root));
    let d = (app.root.as_mut() as &mut dyn Any)
        .downcast_mut::<Dialog>()
        .unwrap();
    d.set_content(
        Column::new()
            .push(Button::new("A").with_id(a))
            .push(Button::new("B").with_id(a)),
    );
    publish(
        &mut app,
        Intents {
            direct: Some(Explicit(None)),
            ..Intents::default()
        },
    );
    check(&mut app, None, &events);
    assert!(app.is_locked());
    assert!(dialog(&app).needs_initial_focus());
    assert_eq!(app.history.prev_modals, stack);
    assert!(app.history.prev_modal.is_none());
    assert!(!app.history.explicit_clear);
}

/// S-020. An empty order cannot consume entry or force a scroll reset.
#[test]
fn empty_order_keeps_the_entry_flag() {
    let (mut app, [a, ..]) = screen();
    let d = (app.root.as_mut() as &mut dyn Any)
        .downcast_mut::<Dialog>()
        .unwrap();
    let _ = d.open_from(None);
    let mut next = app.a11y_snapshot();
    let turn = Turn::new(&next, &app.id_map, &app.build, &[]);
    let result = app
        .history
        .apply(app.root.as_mut(), &mut app.focus, &turn, Intents::default());
    assert!(!result.decision.modal_reset);
    assert_eq!(app.focus(), None);
    crate::app_a11y_gate::apply_focus_to_snapshot(&mut next, app.focus());
    assert_eq!(next.focus, None);
    next.validate().unwrap();
    let turn = Turn::new(&next, &app.id_map, &app.build, &[]);
    app.history.commit(app.root.as_mut(), &turn, result, false);
    assert!(dialog(&app).needs_initial_focus());
    let _ = app.update_root(|_, _| {});
    check(&mut app, Some(a), &[]);
    assert!(!dialog(&app).needs_initial_focus());
}

/// S-019. A directional traversal ignores the replacement at the removed stop's slot.
#[test]
fn previous_order_supplies_directional_survivors() {
    for backwards in [false, true] {
        let (mut app, [a, b, c, d]) = screen();
        assert!(app.set_focus(Some(b)).0);
        let _ = app.take_a11y_events();
        let x = NodeId::next();
        let dlg = (app.root.as_mut() as &mut dyn Any)
            .downcast_mut::<Dialog>()
            .unwrap();
        let body = (dlg.content_mut() as &mut dyn Any)
            .downcast_mut::<Column>()
            .unwrap();
        *body = [a, x, c, d].into_iter().fold(Column::new(), |col, id| {
            col.push(Button::new("Stop").with_id(id))
        });
        app.layout_tree();
        publish(
            &mut app,
            Intents {
                tab: Some(TabMove { backwards }),
                ..Intents::default()
            },
        );
        let target = if backwards { a } else { c };
        let events = [Destroyed(b), Created(x), FocusChanged(target)];
        check(&mut app, Some(target), &events);
    }
}
