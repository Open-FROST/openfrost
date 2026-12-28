//! A review can be several places below the overlay that names its approval stop.

use super::*;

fn review([sheet, heading, approve]: [NodeId; 3]) -> Dialog {
    let mut d = dialog(Column::new(), sheet, heading, &[approve]).focus_heading_first(true);
    let _ = d.open_from(None);
    d
}

fn check_return(app: &mut App, gone: &[NodeId], review: [NodeId; 3], target: NodeId) {
    let mut events: Vec<_> = gone.iter().copied().map(Destroyed).collect();
    events.extend(review.map(StateChanged));
    events.push(FocusChanged(target));
    check(app, Some(target), &events);
}

fn popups(nodes: [NodeId; 3]) -> (App, [NodeId; 4]) {
    let [_, _, approve] = nodes;
    let make = || popup(Column::new(), Some(approve), Some(approve));
    let (a, b) = (make(), make());
    let (low, high) = (a.menu().id(), b.menu().id());
    let mut app = screen(Host::new(vec![
        Box::new(review(nodes)),
        Box::new(a),
        Box::new(b),
    ]));
    check(&mut app, Some(high), &[]);
    let snap = app.a11y_snapshot();
    let item = |menu| snap.node(menu).unwrap().children[0];
    let gone = [low, item(low), high, item(high)];
    (app, gone)
}

fn close_both(h: &mut Host) {
    let _ = h.child::<MenuLayer>(1).close();
    let _ = h.child::<MenuLayer>(2).close();
}

#[test]
fn sibling_popups_closing_together_cannot_skip_a_new_heading() {
    let nodes @ [_, heading, approve] = ids();
    let (mut app, gone) = popups(nodes);
    update(&mut app, |h: &mut Host| {
        h.child::<Dialog>(0).set_content(buttons(&[approve]));
    });
    check(&mut app, Some(gone[2]), &[]);
    update(&mut app, close_both);
    check_return(&mut app, &gone, nodes, heading);
}

#[test]
fn closing_the_lower_popup_first_cannot_redirect_the_upper_return() {
    let nodes @ [_, heading, approve] = ids();
    let (mut app, [low, first, high, second]) = popups(nodes);
    update(&mut app, |h: &mut Host| {
        h.child::<Dialog>(0).set_content(buttons(&[approve]));
    });
    check(&mut app, Some(high), &[]);
    update(&mut app, |h: &mut Host| {
        let _ = h.child::<MenuLayer>(1).close();
    });
    check(&mut app, Some(high), &[Destroyed(low), Destroyed(first)]);
    assert_eq!(press(&mut app, Key::Escape), Handled::Yes);
    check_return(&mut app, &[high, second], nodes, heading);
}

#[test]
fn sibling_popups_cannot_return_to_a_different_sheet() {
    let original @ [sheet, title, approve] = ids();
    let (mut app, gone) = popups(original);
    let [new, heading] = ids();
    let next = [new, heading, approve];
    update(&mut app, |h: &mut Host| {
        *h.child::<Dialog>(0) = review(next)
    });
    let changes = [
        Destroyed(sheet),
        Destroyed(title),
        Created(new),
        Created(heading),
    ];
    check(&mut app, Some(gone[2]), &changes);
    update(&mut app, close_both);
    check_return(&mut app, &gone, next, heading);
}

fn cover([sheet, title, ok]: [NodeId; 3], opener: Option<NodeId>) -> Dialog {
    let mut d = dialog(Column::new(), sheet, title, &[ok]);
    let _ = d.open_from(opener);
    d
}

#[test]
fn popup_can_return_through_a_dialog_only_to_the_original_review() {
    for replace in [false, true] {
        let nodes @ [_, heading, approve] = ids();
        let upper @ [sheet, title, ok] = ids();
        let p = popup(Column::new(), Some(ok), Some(approve));
        let menu = p.menu().id();
        let mut app = screen(Host::new(vec![
            Box::new(review(nodes)),
            Box::new(cover(upper, None)),
            Box::new(p),
        ]));
        let item = named(&app, "Run");
        if replace {
            update(&mut app, |h: &mut Host| {
                h.child::<Dialog>(0).set_content(buttons(&[approve]));
            });
        }
        check(&mut app, Some(menu), &[]);
        update(&mut app, |h: &mut Host| {
            let _ = h.child::<Dialog>(1).close();
            let _ = h.child::<MenuLayer>(2).close();
        });
        let gone = [sheet, title, ok, menu, item];
        let target = if replace { heading } else { approve };
        check_return(&mut app, &gone, nodes, target);
    }
}

#[test]
fn replacing_the_cover_keeps_its_original_return() {
    for replace in [false, true] {
        let nodes @ [_, heading, approve] = ids();
        let upper @ [_, _, ok] = ids();
        let mut app = screen(Host::new(vec![
            Box::new(review(nodes)),
            Box::new(cover(upper, Some(approve))),
        ]));
        if replace {
            update(&mut app, |h: &mut Host| {
                h.child::<Dialog>(0).set_content(buttons(&[approve]));
            });
        }
        check(&mut app, Some(ok), &[]);
        update(&mut app, |h: &mut Host| {
            h.child::<Dialog>(1).set_content(buttons(&[ok]));
        });
        check(&mut app, Some(ok), &[]);
        assert_eq!(press(&mut app, Key::Escape), Handled::Yes);
        let target = if replace { heading } else { approve };
        check_return(&mut app, &upper, nodes, target);
    }
}

// The popup keeps the review covered while the header shrinks and grows.
fn clipped(nodes: [NodeId; 3], replace: bool) -> (App, [NodeId; 5]) {
    let [_, _, approve] = nodes;
    let upper @ [sheet, title, ok] = ids();
    let action = header::with_dialog(cover(upper, Some(approve)));
    let mut popup = MenuLayer::new(Column::new());
    let menu = popup.open_at("Ctx", command(), Point::ZERO, None);
    let mut app = screen(Host::new(vec![
        Box::new(review(nodes)),
        Box::new(action),
        Box::new(popup),
    ]));
    app.resize(header::TALL, 1.0);
    check(&mut app, Some(menu), &[]);
    app.resize(header::SHORT, 1.0);
    assert!(app.a11y_snapshot().node(sheet).is_none());
    check(&mut app, Some(menu), &upper.map(Destroyed));
    if replace {
        update(&mut app, |h: &mut Host| {
            h.child::<Dialog>(0).set_content(buttons(&[approve]));
        });
        check(&mut app, Some(menu), &[]);
    }
    app.release_destroyed_a11y(&upper);
    app.resize(header::TALL, 1.0);
    check(&mut app, Some(menu), &upper.map(Created));
    let item = named(&app, "Run");
    (app, [sheet, title, ok, menu, item])
}

#[test]
fn a_dialog_hidden_in_a_header_keeps_its_original_review() {
    for replace in [false, true] {
        let nodes @ [_, heading, approve] = ids();
        let (mut app, gone) = clipped(nodes, replace);
        update(&mut app, |h: &mut Host| {
            header::close_dialog(h.child(1));
            let _ = h.child::<MenuLayer>(2).close();
        });
        let target = if replace { heading } else { approve };
        check_return(&mut app, &gone, nodes, target);
    }
}

#[test]
fn dialog_opened_as_the_sheet_changes_keeps_the_published_stop() {
    let old @ [_, _, approve] = ids();
    let [sheet, heading] = ids();
    let next = [sheet, heading, approve];
    let upper @ [_, _, ok] = ids();
    let mut app = screen(Host::new(vec![Box::new(review(old))]));
    update(&mut app, |h: &mut Host| {
        h.children.push(Box::new(cover(upper, Some(approve))));
        *h.child::<Dialog>(0) = review(next);
    });
    let _ = app.take_a11y_events();
    app.republish();
    check(&mut app, Some(ok), &[]);
    assert_eq!(press(&mut app, Key::Escape), Handled::Yes);
    check_return(&mut app, &upper, next, heading);
}

#[test]
fn popup_opened_as_a_covered_review_changes_uses_the_last_unlocked_stack() {
    let nodes @ [_, heading, approve] = ids();
    let upper @ [sheet, title, ok] = ids();
    let mut app = screen(Host::new(vec![
        Box::new(review(nodes)),
        Box::new(cover(upper, None)),
    ]));
    check(&mut app, Some(ok), &[]);
    let p = popup(Column::new(), Some(ok), Some(approve));
    let menu = p.menu().id();
    update(&mut app, |h: &mut Host| {
        h.child::<Dialog>(0).set_content(buttons(&[approve]));
        h.children.push(Box::new(p));
    });
    let item = named(&app, "Run");
    let _ = app.take_a11y_events();
    check(&mut app, Some(menu), &[]);
    update(&mut app, |h: &mut Host| {
        let _ = h.child::<Dialog>(1).close();
        let _ = h.child::<MenuLayer>(2).close();
    });
    check_return(&mut app, &[sheet, title, ok, menu, item], nodes, heading);
}
