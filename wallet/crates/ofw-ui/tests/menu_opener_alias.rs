#![forbid(unsafe_code)]

//! A keyed widget rebuilt before the bridge releases its old node has two ids: the one it holds
//! and the live one its node publishes under. A popup open for it keeps the stop it learned when
//! it reopens for the widget under the other id, while open or after a close in the same update.

use std::any::Any;

use ofw_ui::widgets::table::{Align, Column as TableCol, Table, TableModel};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yResult, A11yValue, App, Event, EventCx, Handled, Key,
    LayoutCx, MenuEntry, MenuLayer, MenuSpec, Mods, NodeId, NodeIdMap, PaintCx, Point, Role, Size,
    States, Theme, Widget,
};

const TABLE_KEY: &str = "t";

struct OneRow;

impl TableModel for OneRow {
    fn rows(&self) -> usize {
        1
    }
    fn revision(&self) -> u64 {
        1
    }
    fn row_key(&self, r: usize) -> u64 {
        r as u64 + 1
    }
    fn cell(&self, _: usize, _: usize) -> String {
        "x".into()
    }
    fn sort(&mut self, _: usize, _: bool) {}
}

/// `Shown` places its table only while `shown`, so hiding it destroys the table's nodes.
struct Shown {
    id: NodeId,
    shown: bool,
    table: Table,
}

impl Widget for Shown {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.table.layout(cx, max)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        self.shown.then(|| b.build_child(&self.table)).flatten()
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        self.shown
            .then_some(&self.table as &dyn Widget)
            .into_iter()
            .collect()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        let table = &mut self.table as &mut dyn Widget;
        self.shown.then_some(table).into_iter().collect()
    }
}

fn layer(r: &mut dyn Widget) -> &mut MenuLayer {
    (r as &mut dyn Any).downcast_mut::<MenuLayer>().unwrap()
}

fn shown(r: &mut dyn Widget) -> &mut Shown {
    let bg = layer(r).background_mut() as &mut dyn Any;
    bg.downcast_mut::<Shown>().unwrap()
}

/// `aliased_app` shows a table behind a menu layer, hides it and shows it again, so the table
/// holds one id and publishes under another. It returns the app, both ids and the header stop.
fn aliased_app() -> (App, NodeId, NodeId, NodeId) {
    let mut ids = NodeIdMap::new();
    let held = ids.id_for_key(A11yKey::widget(TABLE_KEY));
    let col = TableCol {
        title: "Amt".into(),
        width: 140.0,
        min_width: 40.0,
        align: Align::Right,
        sortable: true,
    };
    let table = Table::new(vec![col], Box::new(OneRow)).with_id(held);
    let header = table.header_row_id();
    let bg = Shown {
        id: ids.id_for_key(A11yKey::widget("shown")),
        shown: true,
        table,
    };
    let mut app = App::with_id_map(Box::new(MenuLayer::new(bg)), Theme::light(), ids);
    app.resize(Size::new(360.0, 220.0), 1.0);
    let mut live = held;
    for on in [false, true] {
        let _ = app.update_root(|r, ids| {
            shown(r).shown = on;
            live = ids.id_for_key(A11yKey::widget(TABLE_KEY));
        });
    }
    (app, held, live, header)
}

fn spec() -> MenuSpec {
    MenuSpec {
        items: vec![MenuEntry::Item {
            id: 1,
            title: "Go".into(),
            key: None,
            enabled: true,
        }],
    }
}

fn open(app: &mut App, opener: NodeId, close_first: bool) {
    let _ = app.update_root(|r, _| {
        if close_first {
            let _ = layer(r).close();
        }
        let _ = layer(r).open_at("Ctx", spec(), Point::ZERO, Some(opener));
    });
    let snap = app.a11y_snapshot();
    let node = app.focus().and_then(|f| snap.node(f));
    let menu = node.is_some_and(|n| n.role == Role::Menu && n.states.contains(States::MODAL));
    assert!(menu, "the popup took no focus");
}

#[test]
fn popup_reopened_under_another_id_of_its_opener_returns_to_the_learned_stop() {
    for (live_first, close_first) in [(true, false), (false, false), (true, true), (false, true)] {
        let (mut app, held, live, header) = aliased_app();
        assert_ne!(held, live, "the table publishes under its held id");
        let _ = app.set_focus(Some(header));
        let stop = app.focus().expect("the header takes focus");
        let (first, again) = if live_first {
            (live, held)
        } else {
            (held, live)
        };
        open(&mut app, first, false);
        open(&mut app, again, close_first);
        escape(&mut app);
        let case = format!("live first: {live_first}, close first: {close_first}");
        assert_eq!(app.focus(), Some(stop), "{case}");
    }
}

fn escape(app: &mut App) {
    let _ = app.handle(Event::Key {
        key: Key::Escape,
        mods: Mods::NONE,
        down: true,
    });
}

/// The table leaves the tree while its popup stays open, and comes back in the update that
/// refreshes the popup under its held id. Before that update's build, neither id has a live
/// node, but both still belong to the table's key.
#[test]
fn popup_refreshed_as_its_opener_returns_keeps_the_learned_stop() {
    let (mut app, held, live, header) = aliased_app();
    let _ = app.set_focus(Some(header));
    open(&mut app, live, false);
    let _ = app.update_root(|r, _| shown(r).shown = false);
    let _ = app.update_root(|r, _| {
        shown(r).shown = true;
        let _ = layer(r).open_at("Ctx", spec(), Point::ZERO, Some(held));
    });
    escape(&mut app);
    let snap = app.a11y_snapshot();
    let node = app.focus().and_then(|f| snap.node(f));
    let on_header = node.is_some_and(|n| n.role == Role::Row);
    assert!(on_header, "focus returned to {node:?}, not the header row");
}
