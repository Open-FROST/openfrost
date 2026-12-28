use super::*;
use std::cell::Cell;
use std::rc::Rc;
pub use Case::*;

pub enum Case {
    Refresh,
    Locked,
    Unlocking,
    ReopenAndClose,
    Reopen,
}

pub fn change_opener(case: Case) {
    let [a, b, c] = ids();
    let bg = buttons(&[a, b, c]).push(lock());
    let mut app = screen(MenuLayer::new(bg));
    assert!(app.set_focus(Some(a)).0);
    update(&mut app, |p: &mut MenuLayer| {
        let _ = p.open_at("Ctx", command(), Point::ZERO, Some(a));
    });
    let menu = named(&app, "Ctx");
    let item = named(&app, "Run");
    let _ = app.take_a11y_events();
    check(&mut app, Some(menu), &[]);
    if matches!(case, Locked | Unlocking) {
        locked_refresh(&mut app, b, matches!(case, Locked));
        return;
    }
    update(&mut app, |p| change(p, &case, b, c));
    finish(&mut app, case, [a, b, c], menu, item);
}

fn change(p: &mut MenuLayer, case: &Case, b: NodeId, c: NodeId) {
    if !matches!(case, Refresh) {
        let _ = p.close();
    }
    if matches!(case, ReopenAndClose) {
        let _ = p.open_at_with_focus("Tmp", command(), Point::ZERO, Some(b), Some(c));
    } else {
        let _ = p.open_at("Ctx", command(), Point::ZERO, Some(b));
    }
    if !matches!(case, Reopen) {
        let _ = p.close();
    }
}

fn finish(app: &mut App, case: Case, stops: [NodeId; 3], menu: NodeId, item: NodeId) {
    let target = match case {
        Refresh => Some(stops[0]),
        ReopenAndClose => None,
        Reopen => {
            check(app, Some(menu), &[]);
            assert_eq!(press(app, Key::Escape), Handled::Yes);
            Some(stops[1])
        }
        Locked | Unlocking => unreachable!(),
    };
    let events = closed(
        menu,
        item,
        &stops,
        target.unwrap_or(app.a11y_snapshot().root),
    );
    check(app, target, &events);
}

fn set_lock(p: &mut MenuLayer, armed: bool) {
    cast::<Lock>(p.background_mut().children_mut().pop().unwrap()).armed = armed;
}

fn locked_refresh(app: &mut App, b: NodeId, during_lock: bool) {
    let old = app.a11y_snapshot();
    update(app, |p: &mut MenuLayer| {
        set_lock(p, true);
        if during_lock {
            let _ = p.open_at("Tmp", command(), Point::ZERO, Some(b));
        }
    });
    assert!(app.is_locked());
    let mut events: Vec<_> = old.nodes.iter().skip(1).map(|n| Destroyed(n.id)).collect();
    events.push(FocusChanged(old.root));
    check(app, None, &events);
    update(app, |p: &mut MenuLayer| {
        set_lock(p, false);
        if !during_lock {
            let _ = p.open_at("Tmp", command(), Point::ZERO, Some(b));
        }
        let _ = p.close();
    });
    let snap = app.a11y_snapshot();
    let a = named(app, "Choice 0");
    let mut events: Vec<_> = snap.nodes.iter().skip(1).map(|n| Created(n.id)).collect();
    events.push(FocusChanged(a));
    check(app, Some(a), &events);
}

fn host(a: NodeId, b: NodeId, stop: Option<NodeId>) -> Host {
    let mut h = Host::new(vec![Box::new(MenuLayer::new(buttons(&[a, b])))]);
    let flag = Rc::new(Cell::new(false));
    let reopen = flag.clone();
    h.event = Some(Box::new(move |h, cx, _| {
        assert_eq!(h.child::<MenuLayer>(0).close(), stop);
        flag.set(true);
        cx.request_layout(h);
        Handled::Yes
    }));
    h.layout = Some(Box::new(move |h| {
        if reopen.take() {
            let p = h.child::<MenuLayer>(0);
            let _ = p.open_at("Ctx", command(), Point::ZERO, Some(a));
        }
    }));
    h
}

pub fn reopen_in_layout(a: NodeId, b: NodeId, stop: Option<NodeId>) {
    let mut app = screen(host(a, b, stop));
    update(&mut app, |h: &mut Host| {
        let p = h.child::<MenuLayer>(0);
        let _ = p.open_at_with_focus("Ctx", command(), Point::ZERO, Some(a), stop);
        let _ = p.open_at("Ctx", command(), Point::ZERO, Some(a));
        assert_eq!(p.close(), stop);
        let _ = p.open_at("Ctx", command(), Point::ZERO, Some(a));
    });
    let menu = named(&app, "Ctx");
    let item = named(&app, "Run");
    let _ = app.take_a11y_events();
    check(&mut app, Some(menu), &[]);
    assert_eq!(click(&mut app, Point::new(300.0, 180.0)), Handled::Yes);
    assert!(get::<MenuLayer>(app.root().children()[0]).is_open());
    check(&mut app, Some(menu), &[]);
    assert_eq!(press(&mut app, Key::Escape), Handled::Yes);
    let target = stop.unwrap_or(app.a11y_snapshot().root);
    check(&mut app, stop, &closed(menu, item, &[a, b], target));
}

#[test]
fn switching_away_and_back_drops_the_old_named_stop() {
    for close_first in [false, true] {
        let [a, b, c] = ids();
        let p = popup(buttons(&[a, b, c]), Some(a), Some(c));
        let menu = p.menu().id();
        let mut app = screen(p);
        let item = named(&app, "Run");
        check(&mut app, Some(menu), &[]);
        update(&mut app, |p: &mut MenuLayer| {
            if close_first {
                let _ = p.close();
            }
            for opener in [a, b, a] {
                let _ = p.open_at("Ctx", command(), Point::ZERO, Some(opener));
            }
        });
        check(&mut app, Some(menu), &[]);
        assert_eq!(press(&mut app, Key::Escape), Handled::Yes);
        check(&mut app, Some(a), &closed(menu, item, &[a, b, c], a));
    }
}

pub struct Publisher(pub NodeId, pub NodeId);

impl Widget for Publisher {
    fn id(&self) -> NodeId {
        self.0
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        vec![self.1]
    }
    fn layout(&mut self, _: &mut LayoutCx, max: Size) -> Size {
        max
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut n = A11yNode::new(self.1, Role::Button, "Other", Rect::ZERO);
        n.states.insert(States::FOCUSABLE);
        Some(b.add_leaf(n))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![]
    }
}
