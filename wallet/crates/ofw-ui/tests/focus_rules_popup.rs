#![forbid(unsafe_code)]
pub mod focus_support;
use focus_support::*;
use ofw_ui::A11yEvent::*;
use ofw_ui::*;

#[test]
fn popup_return_stays_with_the_first_review_opened_beneath_it() {
    for replace in [false, true] {
        let [op, sheet, heading, approve] = ids();
        let d = dialog(buttons(&[op]), sheet, heading, &[approve]).focus_heading_first(true);
        let p = popup(d, Some(op), Some(approve));
        let menu = p.menu().id();
        let mut app = screen(p);
        let item = named(&app, "Run");
        check(&mut app, Some(menu), &[]);
        update(&mut app, |p: &mut MenuLayer| {
            let _ = cast::<Dialog>(p.background_mut()).open_from(Some(op));
        });
        let review = [sheet, heading, approve];
        check(&mut app, Some(menu), &review.map(Created));
        if replace {
            update(&mut app, |p: &mut MenuLayer| {
                cast::<Dialog>(p.background_mut()).set_content(buttons(&[approve]));
            });
            check(&mut app, Some(menu), &[]);
        }
        let target = if replace { heading } else { approve };
        assert_eq!(press(&mut app, Key::Escape), Handled::Yes);
        let events = closed(menu, item, &review, target);
        check(&mut app, Some(target), &events);
    }
}

fn expand_and_collapse(app: &mut App, menu: NodeId, more: NodeId, escape: bool) {
    action(app, more, A11yAction::Press);
    let child = named(app, "Child");
    let sub = app.a11y_snapshot().node(child).unwrap().parent.unwrap();
    let active = |id| ActiveDescendantChanged {
        container: menu,
        active: Some(id),
    };
    let events = [
        Created(sub),
        Created(child),
        StateChanged(more),
        active(child),
    ];
    check(app, Some(menu), &events);
    assert!(get::<MenuLayer>(app.root()).is_open());
    if escape {
        assert_eq!(press(app, Key::Escape), Handled::Yes);
    } else {
        action(app, menu, A11yAction::Cancel);
    }
    let events = [
        Destroyed(sub),
        Destroyed(child),
        StateChanged(more),
        active(more),
    ];
    check(app, Some(menu), &events);
    assert!(get::<MenuLayer>(app.root()).is_open());
}

/// S-025. Only cancelling the root menu restores the opener.
#[test]
fn submenu_collapse_keeps_popup_focus() {
    let [op] = ids();
    let mut layer = MenuLayer::new(buttons(&[op]));
    let item = MenuEntry::Item {
        id: 99,
        title: "Child".into(),
        key: None,
        enabled: true,
    };
    let sub = MenuSpec { items: vec![item] }.with_submenu_id(1);
    let more = MenuEntry::Submenu {
        title: "More".into(),
        spec: sub,
    };
    let spec = MenuSpec { items: vec![more] };
    let menu = layer.open_at("Ctx", spec, Point::new(8.0, 8.0), Some(op));
    let mut app = screen(layer);
    let id = named(&app, "More");
    for escape in [true, false] {
        expand_and_collapse(&mut app, menu, id, escape);
    }
    action(&mut app, menu, A11yAction::Cancel);
    check(&mut app, Some(op), &closed(menu, id, &[op], op));
    assert!(!get::<MenuLayer>(app.root()).is_open());
}

/// S-028. A gap with no opener breaks the named return chain.
#[test]
fn opening_without_an_opener_breaks_continuity() {
    let [a, b] = ids();
    let p = popup(buttons(&[a, b]), Some(a), Some(b));
    let menu = p.menu().id();
    let mut h = Host::new(vec![Box::new(p)]);
    let gap = std::rc::Rc::new(std::cell::Cell::new(false));
    let reopen = gap.clone();
    h.event = Some(Box::new(move |h, cx, _| {
        gap.set(true);
        let p = h.child::<MenuLayer>(0);
        let _ = p.close();
        let _ = p.open_at("Gap", command(), Point::ZERO, None);
        cx.request_layout(h);
        Handled::Yes
    }));
    h.layout = Some(Box::new(move |h| {
        if reopen.take() {
            let _ = h
                .child::<MenuLayer>(0)
                .open_at("Ctx", command(), Point::ZERO, Some(a));
        }
    }));
    let mut app = screen(h);
    let item = named(&app, "Run");
    assert_eq!(click(&mut app, Point::new(300.0, 180.0)), Handled::Yes);
    check(&mut app, Some(menu), &[]);
    assert_eq!(press(&mut app, Key::Escape), Handled::Yes);
    check(&mut app, Some(a), &closed(menu, item, &[a, b], a));
}

/// S-030. An ancestor may declare the opener's published button.
#[test]
fn implicit_restore_accepts_publisher_beneath_stop_owner() {
    let [other, x] = ids();
    let mut wrapper = Host::new(vec![Box::new(buttons(&[x]))]);
    wrapper.stops.push(x);
    let mut app = screen(MenuLayer::new(buttons(&[other]).push(wrapper)));
    assert!(app.set_focus(Some(other)).0);
    update(&mut app, |p: &mut MenuLayer| {
        let _ = p.open_at("Ctx", command(), Point::ZERO, Some(x));
    });
    let menu = app.focus().unwrap();
    let item = named(&app, "Run");
    let _ = app.take_a11y_events();
    assert_eq!(press(&mut app, Key::Escape), Handled::Yes);
    check(&mut app, Some(x), &closed(menu, item, &[other, x], x));
}

#[path = "focus_support/popup_header.rs"]
mod header;

fn reopen_dialog(app: &mut App, [a, b, sheet, heading, inner]: [NodeId; 5]) {
    assert!(app.set_focus(Some(a)).0);
    check(app, Some(a), &[StateChanged(b), FocusChanged(a)]);
    update(app, |d: &mut Dialog| {
        let _ = d.open_from(Some(a));
    });
    let mut events = vec![Created(sheet), Created(heading), Created(inner)];
    events.extend([StateChanged(a), StateChanged(b), FocusChanged(inner)]);
    check(app, Some(inner), &events);
    assert_eq!(get::<Dialog>(app.root()).scroll_offset(), 0.0);
}

/// S-023. The upper return wins even when both overlays disappear together.
#[test]
fn closing_popup_and_enclosing_dialog_restores_the_popup_target() {
    for outer_first in [false, true] {
        let [a, b, sheet, heading, inner] = ids();
        let p = popup(buttons(&[inner]), Some(inner), Some(b));
        let menu = p.menu().id();
        let mut d = Dialog::new(buttons(&[a, b]), p)
            .sheet_id(sheet)
            .heading_id(heading);
        let _ = d.open_from(Some(a));
        let mut app = screen(d);
        let item = named(&app, "Run");
        check(&mut app, Some(menu), &[]);
        update(&mut app, |d: &mut Dialog| {
            if outer_first {
                let _ = d.close();
            }
            let _ = cast::<MenuLayer>(d.content_mut()).close();
            if !outer_first {
                let _ = d.close();
            }
        });
        let gone = [sheet, heading, inner, menu, item];
        let mut events = gone.map(Destroyed).to_vec();
        events.extend([StateChanged(a), StateChanged(b), FocusChanged(b)]);
        check(&mut app, Some(b), &events);
        app.release_destroyed_a11y(&gone);
        reopen_dialog(&mut app, [a, b, sheet, heading, inner]);
    }
}

/// S-024. Hiding the action dismisses the popup for good.
#[test]
fn clipped_header_returns_focus_and_does_not_resurrect_its_popup() {
    let (mut app, action, menu, bg) = header::screen_with_action();
    assert!(app.set_focus(Some(bg)).0);
    header::open(&mut app, action, bg);
    let item = named(&app, "Run");
    let _ = app.take_a11y_events();
    check(&mut app, Some(menu), &[]);
    let mut events = vec![Destroyed(action), Destroyed(menu), Destroyed(item)];
    events.extend(header::exposed(&app, Some(action)));
    events.push(FocusChanged(bg));
    app.resize(header::SHORT, 1.0);
    assert!(app.a11y_snapshot().node(menu).is_none());
    check(&mut app, Some(bg), &events);
    app.resize(header::TALL, 1.0);
    assert!(app.a11y_snapshot().node(menu).is_none());
    let send = named(&app, "Send");
    check(&mut app, Some(bg), &[Created(send)]);
}

#[test]
fn covered_popup_waits_until_the_cover_closes() {
    let [op, sheet, heading, ok] = ids();
    let p = popup(buttons(&[op]), Some(op), Some(op));
    let menu = p.menu().id();
    let mut d = dialog(p, sheet, heading, &[ok]);
    let _ = d.open_from(None);
    let mut app = screen(d);
    check(&mut app, Some(ok), &[]);
    let item = named(&app, "Run");
    update(&mut app, |d: &mut Dialog| {
        let _ = d.close();
    });
    let mut events = vec![Destroyed(sheet), Destroyed(heading), Destroyed(ok)];
    events.extend([StateChanged(menu), StateChanged(item), FocusChanged(menu)]);
    events.push(ActiveDescendantChanged {
        container: menu,
        active: Some(item),
    });
    check(&mut app, Some(menu), &events);
}

#[path = "focus_support/popup_replay.rs"]
mod replay;

/// S-026. A refresh keeps the published return. Closing first starts a new opening.
#[test]
fn close_uses_the_last_published_target_of_this_opening() {
    for case in [replay::Refresh, replay::ReopenAndClose, replay::Reopen] {
        replay::change_opener(case);
    }
}

/// S-026. A locked refresh cannot replace the published opener on unlock.
#[test]
fn close_on_unlock_keeps_the_published_target() {
    replay::change_opener(replay::Locked);
    replay::change_opener(replay::Unlocking);
}

/// S-027. A plain reopen in layout retains the pre-layout close's named stop.
#[test]
fn same_opener_across_layout_preserves_the_close_preview() {
    let [a, b] = ids();
    for stop in [Some(b), None] {
        replay::reopen_in_layout(a, b, stop);
    }
}

/// S-029. A widget id alone does not own another publisher's button.
#[test]
fn implicit_restore_rejects_an_impostor() {
    let impostor = Host::new(vec![]);
    let x = impostor.id;
    let publisher = replay::Publisher(NodeId::next(), x);
    let bg = Column::new().push(impostor).push(publisher);
    let mut app = screen(MenuLayer::new(bg));
    check(&mut app, None, &[]);
    update(&mut app, |p: &mut MenuLayer| {
        let _ = p.open_at("Ctx", command(), Point::ZERO, Some(x));
    });
    let menu = named(&app, "Ctx");
    let item = named(&app, "Run");
    let _ = app.take_a11y_events();
    check(&mut app, Some(menu), &[]);
    assert_eq!(press(&mut app, Key::Escape), Handled::Yes);
    let events = closed(menu, item, &[x], app.a11y_snapshot().root);
    check(&mut app, None, &events);
    assert!(app.set_focus(Some(x)).0);
    check(&mut app, Some(x), &[FocusChanged(x)]);
}

#[path = "focus_support/popup_binding.rs"]
mod binding;

#[path = "focus_support/popup_stack.rs"]
mod stack;
