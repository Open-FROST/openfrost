#![forbid(unsafe_code)]

//! An overlay that reopens in the turn that closed it takes its initial focus, and a popup opened
//! by a callback that then panics still returns focus to its opener after `App::republish`. A
//! popup that reopens for its opener keeps the stop it holds, learned or named.

use std::any::Any;
use std::panic::{catch_unwind, AssertUnwindSafe};

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, App, Button, Dialog, Event,
    EventCx, Handled, Key, LayoutCx, MenuEntry, MenuLayer, MenuSpec, Mods, MouseButton, NodeId,
    NodeIdMap, PaintCx, Point, Rect, Role, Size, States, Theme, Widget,
};

fn id(ids: &mut NodeIdMap, k: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(k))
}

fn dialog_app(with_opener: bool) -> (App, NodeId) {
    let mut ids = NodeIdMap::new();
    let (bg, ok) = (id(&mut ids, "bg"), id(&mut ids, "ok"));
    let mut dlg = Dialog::new(Button::new("BG").with_id(bg), Button::new("OK").with_id(ok));
    let _ = dlg.open_from(with_opener.then_some(bg));
    let mut app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    app.resize(Size::new(400.0, 260.0), 1.0);
    (app, ok)
}

#[test]
fn dialog_closed_and_reopened_in_one_update_takes_initial_focus() {
    for with_opener in [false, true] {
        let (mut app, ok) = dialog_app(with_opener);
        assert_eq!(app.focus(), Some(ok));
        let _ = app.update_root(|r, _| {
            let dlg = (r as &mut dyn Any).downcast_mut::<Dialog>().unwrap();
            let back = dlg.close();
            let _ = dlg.open_from(back);
        });
        assert_eq!(app.focus(), Some(ok), "opener present: {with_opener}");
    }
}

fn go_spec() -> MenuSpec {
    MenuSpec {
        items: vec![MenuEntry::Item {
            id: 1,
            title: "Go".into(),
            key: None,
            enabled: true,
        }],
    }
}

/// `Host` hands each click to `on_click` with its menu layer before any child sees the click.
struct Host {
    id: NodeId,
    layer: MenuLayer,
    size: Size,
    on_click: fn(&mut MenuLayer),
}

impl Widget for Host {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.size = self.layer.layout(cx, max);
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(Rect::from_origin_size(Point::ZERO, self.size), &self.layer);
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !matches!(ev, Event::MouseDown { .. }) || !cx.runs_for(self) {
            return Handled::No;
        }
        (self.on_click)(&mut self.layer);
        cx.request_layout(self);
        Handled::Yes
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(&self.layer)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.layer]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.layer]
    }
}

/// `Pad` publishes one focusable button under `stop`, a node id other than its own widget id, so
/// a menu it opens must learn the focused stop to return to it.
struct Pad {
    id: NodeId,
    stop: NodeId,
}

impl Widget for Pad {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        Size::new(80.0, 32.0)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        vec![self.stop]
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let bounds = b.bounds(Size::new(80.0, 32.0));
        let mut n = A11yNode::new(self.stop, Role::Button, "Pad", bounds);
        n.states.insert(States::FOCUSABLE);
        Some(b.add_leaf(n))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

/// `host_app` returns the app and the focus stop of the `Pad` behind the menu layer.
fn host_app(on_click: fn(&mut MenuLayer)) -> (App, NodeId) {
    let mut ids = NodeIdMap::new();
    let (pad, opener) = (id(&mut ids, "pad"), id(&mut ids, "stop"));
    let host = Host {
        id: NodeId::next(),
        layer: MenuLayer::new(Pad {
            id: pad,
            stop: opener,
        }),
        size: Size::ZERO,
        on_click,
    };
    let mut app = App::with_id_map(Box::new(host), Theme::light(), ids);
    app.resize(Size::new(360.0, 220.0), 1.0);
    (app, opener)
}

/// `assert_menu_focused` checks that the published popup menu holds keyboard focus.
fn assert_menu_focused(app: &App, when: &str) {
    let snap = app.a11y_snapshot();
    let node = app.focus().and_then(|f| snap.node(f));
    let menu = node.is_some_and(|n| n.role == Role::Menu && n.states.contains(States::MODAL));
    assert!(menu, "{when}: the popup menu does not hold focus");
}

fn escape(app: &mut App) {
    let _ = app.handle(Event::Key {
        key: Key::Escape,
        mods: Mods::NONE,
        down: true,
    });
}

fn click(app: &mut App) -> Vec<ofw_ui::AppEffect> {
    app.handle(Event::MouseDown {
        at: Point::new(300.0, 200.0),
        button: MouseButton::Left,
        clicks: 1,
        mods: Mods::NONE,
    })
}

fn open_or_panic(layer: &mut MenuLayer) {
    if layer.is_open() {
        return;
    }
    let opener = layer.background().id();
    let _ = layer.open_at("Ctx", go_spec(), Point::ZERO, Some(opener));
    panic!("callback failed after opening the menu");
}

#[test]
fn popup_opened_before_a_caught_panic_restores_its_opener_after_republish() {
    let (mut app, opener) = host_app(open_or_panic);
    let _ = app.set_focus(Some(opener));
    assert!(catch_unwind(AssertUnwindSafe(|| click(&mut app))).is_err());
    app.republish();
    assert_menu_focused(&app, "republished");
    escape(&mut app);
    assert_eq!(app.focus(), Some(opener));
}

fn reopen(layer: &mut MenuLayer) {
    let _ = layer.close();
    let _ = layer.open_at("Again", go_spec(), Point::ZERO, None);
}

#[test]
fn popup_closed_and_reopened_in_one_event_keeps_focus() {
    let (mut app, _) = host_app(reopen);
    let mut mid = None;
    let _ = app.update_root(|r, _| {
        let host = (r as &mut dyn Any).downcast_mut::<Host>().unwrap();
        mid = Some(host.layer.open_at("Ctx", go_spec(), Point::ZERO, None));
    });
    assert_eq!(app.focus(), mid);
    let _ = click(&mut app);
    assert_eq!(app.focus(), mid);
}

fn open_for_pad(layer: &mut MenuLayer) {
    let pad = layer.background().id();
    let _ = layer.open_at("Ctx", go_spec(), Point::ZERO, Some(pad));
}

/// A popup reopens for its opener either after a close in the same update, or while it is still
/// open, as a refresh or a second click at another anchor does.
#[test]
fn popup_reopened_for_its_opener_in_one_update_still_returns_to_the_learned_stop() {
    for close_first in [true, false] {
        let (mut app, stop) = host_app(open_for_pad);
        let _ = app.set_focus(Some(stop));
        let _ = click(&mut app);
        assert_menu_focused(&app, "opened");
        let _ = app.update_root(|r, _| {
            let layer = host_layer(r);
            if close_first {
                let _ = layer.close();
            }
            open_for_pad(layer);
        });
        assert_menu_focused(&app, "reopened");
        escape(&mut app);
        assert_eq!(app.focus(), Some(stop), "close first: {close_first}");
    }
}

fn host_layer(r: &mut dyn Widget) -> &mut MenuLayer {
    &mut (r as &mut dyn Any).downcast_mut::<Host>().unwrap().layer
}

/// A plain reopening for the same opener keeps the stop the first opening named, while open or
/// after a close in the same update.
#[test]
fn popup_opened_with_a_named_stop_keeps_it_through_a_plain_reopen() {
    for close_first in [true, false] {
        let (mut app, stop) = host_app(|_| {});
        let _ = app.set_focus(Some(stop));
        let _ = app.update_root(|r, _| {
            let layer = host_layer(r);
            let pad = Some(layer.background().id());
            let _ = layer.open_at_with_focus("Ctx", go_spec(), Point::ZERO, pad, Some(stop));
        });
        assert_menu_focused(&app, "opened");
        let _ = app.update_root(|r, _| {
            let layer = host_layer(r);
            if close_first {
                let _ = layer.close();
            }
            open_for_pad(layer);
        });
        assert_menu_focused(&app, "reopened");
        escape(&mut app);
        assert_eq!(app.focus(), Some(stop), "close first: {close_first}");
    }
}
