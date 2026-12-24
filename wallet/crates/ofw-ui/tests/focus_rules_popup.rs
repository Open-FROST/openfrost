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
