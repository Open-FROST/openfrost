use super::*;
use std::cell::Cell;
use std::rc::Rc;

pub fn on_tab(stop: NodeId, f: impl Fn(&mut Host, &mut EventCx) + 'static) -> Host {
    let mut h = Host::new(vec![Box::new(Button::new("Tab").with_id(stop))]);
    h.stops.push(stop);
    h.event = Some(Box::new(move |h, cx, ev| {
        if matches!(ev, Event::Key { key: Key::Tab, .. }) {
            f(h, cx);
            cx.request_layout(h);
        }
        Handled::No
    }));
    h
}

pub fn tiers() {
    let [a, b, c] = ids();
    let first = on_tab(a, move |h, cx| cx.request_focus(h, Some(c)));
    let (early, late, mut post) = (Host::new(vec![]), Host::new(vec![]), Host::new(vec![]));
    let (x, y) = (early.request.clone(), late.request.clone());
    let flag = Rc::new(Cell::new(false));
    let queue = flag.clone();
    post.layout = Some(Box::new(move |h| {
        if queue.get() {
            h.request.set(Some(Some(b)));
        }
    }));
    let root = Column::new().push(first).push(buttons(&[b, c]));
    let mut app = screen(root.push(early).push(late).push(post));
    assert!(app.set_focus(Some(a)).0);
    let _ = app.take_a11y_events();
    x.set(Some(Some(b)));
    y.set(Some(Some(NodeId::next())));
    let _ = app.update_root(|_, _| {});
    check(&mut app, Some(b), &[StateChanged(a), FocusChanged(b)]);
    assert!(app.set_focus(Some(a)).0);
    let _ = app.take_a11y_events();
    flag.set(true);
    let _ = tab(&mut app, false);
    check(&mut app, Some(c), &[StateChanged(a), FocusChanged(c)]);
}

pub fn change_on_layout(
    root: impl Widget,
    flag: Rc<Cell<bool>>,
    change: impl Fn(&mut Host) + 'static,
) -> Host {
    let mut h = Host::new(vec![Box::new(root)]);
    h.layout = Some(Box::new(move |h| {
        if flag.take() {
            change(h);
        }
    }));
    h
}

pub fn cancel_opens_next() {
    let [sheet, title, a, new, heading, b] = ids();
    let flag = Rc::new(Cell::new(false));
    let open = flag.clone();
    let lower = dialog(Button::new("Open"), new, heading, &[b]);
    let mut d = dialog(lower, sheet, title, &[a]).on_cancel(move |w, cx| {
        open.set(true);
        cx.request_focus(w, Some(a));
    });
    let _ = d.open_from(None);
    let mut app = screen(change_on_layout(d, flag, |h| {
        let _ = cast::<Dialog>(h.child::<Dialog>(0).background_mut()).open_from(None);
    }));
    assert_eq!(press(&mut app, Key::Escape), Handled::Yes);
    let mut events = vec![Destroyed(sheet), Destroyed(title), Destroyed(a)];
    events.extend([Created(new), Created(heading), Created(b), FocusChanged(b)]);
    check(&mut app, Some(b), &events);
}

pub fn cancel_callback() {
    let [sheet, title, ok, alt, upper, heading, top] = ids();
    let mut lower = dialog(Button::new("Open"), sheet, title, &[ok, alt]);
    let _ = lower.open_from(None);
    let mut d =
        dialog(lower, upper, heading, &[top]).on_cancel(move |w, cx| cx.request_focus(w, Some(ok)));
    let _ = d.open_from(Some(alt));
    let mut app = screen(d);
    action(&mut app, upper, A11yAction::Cancel);
    let mut events = vec![Destroyed(upper), Destroyed(heading), Destroyed(top)];
    events.extend([sheet, title, ok, alt].map(StateChanged));
    events.push(FocusChanged(ok));
    check(&mut app, Some(ok), &events);
}

pub fn button_callback(remove: bool) {
    let [id, target] = ids();
    let flag = Rc::new(Cell::new(false));
    let hide = flag.clone();
    let b = Button::new("Press").with_id(id).on_press(move |b, cx| {
        hide.set(remove);
        cx.request_focus(b, Some(target));
        if !remove {
            cx.request_focus(b, Some(NodeId::next()));
        }
    });
    let mut root = change_on_layout(b, flag, |h| {
        h.children.remove(0);
    });
    root.children
        .push(Box::new(Button::new("Target").with_id(target)));
    let mut app = screen(root);
    action(&mut app, id, A11yAction::Press);
    let mut events = Vec::new();
    if remove {
        events.push(Destroyed(id));
    }
    events.push(FocusChanged(target));
    check(&mut app, Some(target), &events);
}

pub enum Activation {
    Action,
    Enter,
    Click,
}

pub fn command_callback(path: Activation) {
    let [op, x] = ids();
    let mut layer = MenuLayer::new(buttons(&[op, x]));
    *layer.menu_mut() = Menu::new("Ctx", command()).on_command(move |m, _, cx| {
        cx.request_focus(m, Some(x));
        cx.request_focus(m, Some(NodeId::next()));
    });
    let menu = layer.open_at("Ctx", command(), Point::ZERO, Some(op));
    let mut app = screen(layer);
    let item = named(&app, "Run");
    match path {
        Activation::Action => action(&mut app, item, A11yAction::Press),
        Activation::Enter => assert_eq!(press(&mut app, Key::Enter), Handled::Yes),
        Activation::Click => {
            let b = app.a11y_snapshot().node(item).unwrap().bounds;
            assert_eq!(
                click(&mut app, Point::new(b.x + b.w / 2.0, b.y + b.h / 2.0)),
                Handled::Yes
            );
        }
    }
    check(&mut app, Some(x), &closed(menu, item, &[op, x], x));
}

pub fn covered_request(during_open: bool) {
    let [sheet, heading, ok] = ids();
    let q = Host::new(vec![]);
    let request = q.request.clone();
    let behind = Column::new().push(Button::new("Open")).push(q);
    let mut d = dialog(behind, sheet, heading, &[ok]);
    if !during_open {
        let _ = d.open_from(None);
    }
    let mut app = screen(d);
    let bg = named(&app, "Open");
    request.set(Some(None));
    update(&mut app, |d: &mut Dialog| {
        if during_open {
            let _ = d.open_from(None);
        }
    });
    let mut events = vec![];
    if during_open {
        events.extend(opening(sheet, heading, ok, bg, ok));
    }
    check(&mut app, Some(ok), &events);
}

pub fn unbuilt_request() {
    let [ok] = ids();
    let q = Host::new(vec![]);
    let request = q.request.clone();
    let mut fail = Host::new(vec![]);
    fail.panic = true;
    let mut catcher = Host::new(vec![Box::new(Column::new().push(fail).push(q))]);
    catcher.catch = true;
    let mut d = Dialog::new(Button::new("Open"), buttons(&[ok]).push(catcher));
    let _ = d.open_from(None);
    let mut app = screen(d);
    request.set(Some(None));
    let _ = app.update_root(|_, _| {});
    check(&mut app, Some(ok), &[]);
}

pub fn direct_composite() {
    let [menu, other] = ids();
    let mut spec = command();
    spec.items.push(MenuEntry::Item {
        id: 2,
        title: "Two".into(),
        key: None,
        enabled: true,
    });
    let sibling = Host::new(vec![]);
    let request = sibling.request.clone();
    let root = Column::new()
        .push(Menu::new("Menu", spec).with_id(menu))
        .push(buttons(&[other]))
        .push(sibling);
    let mut app = screen(root);
    let item = named(&app, "Two");
    request.set(Some(Some(other)));
    action(&mut app, item, A11yAction::Focus);
    assert_eq!(app.a11y_snapshot().active_descendant, Some(item));
    let active = ActiveDescendantChanged {
        container: menu,
        active: Some(item),
    };
    check(&mut app, Some(menu), &[FocusChanged(menu), active]);
}

pub fn opening(
    sheet: NodeId,
    heading: NodeId,
    ok: NodeId,
    bg: NodeId,
    focus: NodeId,
) -> [A11yEvent; 5] {
    [
        Created(sheet),
        Created(heading),
        Created(ok),
        StateChanged(bg),
        FocusChanged(focus),
    ]
}
