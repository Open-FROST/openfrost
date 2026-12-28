use super::*;

/// S-015. The command cannot clear the initialized dialog beneath the popup.
#[test]
fn command_clear_stays_in_the_popup() {
    for keyboard in [true, false] {
        let [sheet, heading, ok] = ids();
        let mut d = dialog(Column::new(), sheet, heading, &[ok]).focus_heading_first(true);
        let _ = d.open_from(None);
        let mut app = screen(MenuLayer::new(d));
        check(&mut app, Some(heading), &[]);
        update(&mut app, |p: &mut MenuLayer| {
            *p.menu_mut() =
                Menu::new("Ctx", command()).on_command(|m, _, cx| cx.request_focus(m, None));
            let _ = p.open_at("Ctx", command(), Point::ZERO, None);
        });
        let item = named(&app, "Run");
        let menu = app.focus().unwrap();
        let _ = app.take_a11y_events();
        if keyboard {
            let _ = press(&mut app, Key::Enter);
        } else {
            action(&mut app, item, A11yAction::Press);
        }
        let events = closed(menu, item, &[sheet, heading, ok], heading);
        check(&mut app, Some(heading), &events);
    }
}

fn review([sheet, heading, approve]: [NodeId; 3]) -> Dialog {
    let mut d = dialog(Column::new(), sheet, heading, &[approve]).focus_heading_first(true);
    let _ = d.open_from(None);
    d
}

#[test]
fn raising_a_popup_cannot_bypass_the_new_review() {
    let old @ [_, _, approve] = ids();
    let [sheet, heading, opener] = ids();
    let new = [sheet, heading, approve];
    let p = popup(Column::new(), Some(approve), Some(approve));
    let menu = p.menu().id();
    let mut app = screen(Host::new(vec![Box::new(review(old)), Box::new(p)]));
    check(&mut app, Some(menu), &[]);
    update(&mut app, |h: &mut Host| {
        h.children.swap(0, 1);
        *h.child::<Dialog>(1) = review(new);
    });
    assert_eq!(app.focus(), Some(heading));
    update(&mut app, |h: &mut Host| {
        h.children.swap(0, 1);
        let _ = h.child::<MenuLayer>(1).open_at_with_focus(
            "Ctx",
            command(),
            Point::ZERO,
            Some(opener),
            Some(approve),
        );
    });
    let item = named(&app, "Run");
    let _ = app.take_a11y_events();
    check(&mut app, Some(menu), &[]);
    let _ = press(&mut app, Key::Escape);
    check(&mut app, Some(heading), &closed(menu, item, &new, heading));
}

#[test]
fn popup_recovers_after_a_cover_or_lock() {
    for locked in [true, false] {
        let mut popup = MenuLayer::new(lock());
        let menu = popup.open_at("Ctx", command(), Point::ZERO, None);
        let nodes = ids();
        let mut app = screen(Host::new(vec![Box::new(popup)]));
        check(&mut app, Some(menu), &[]);
        let item = named(&app, "Run");
        update(&mut app, |h: &mut Host| {
            if locked {
                cast::<Lock>(h.child::<MenuLayer>(0).background_mut()).armed = true;
            } else {
                h.children.push(Box::new(review(nodes)));
            }
        });
        assert_eq!(app.focus(), (!locked).then_some(nodes[1]));
        let _ = app.take_a11y_events();
        if locked {
            app.release_destroyed_a11y(&[menu, item]);
        }
        uncover(&mut app, locked);
        check_popup(&mut app, nodes, menu, item, locked);
    }
}

fn uncover(app: &mut App, locked: bool) {
    update(app, |h: &mut Host| {
        if locked {
            cast::<Lock>(h.child::<MenuLayer>(0).background_mut()).armed = false;
        } else {
            let _ = h.child::<Dialog>(1).close();
        }
    });
}

fn check_popup(app: &mut App, nodes: [NodeId; 3], menu: NodeId, item: NodeId, locked: bool) {
    let mut events = if locked {
        vec![Created(menu), Created(item)]
    } else {
        let mut events = nodes.map(Destroyed).to_vec();
        events.extend([StateChanged(menu), StateChanged(item)]);
        events
    };
    events.push(FocusChanged(menu));
    events.push(ActiveDescendantChanged {
        container: menu,
        active: Some(item),
    });
    check(app, Some(menu), &events);
}
