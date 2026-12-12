//! Shared fixtures for `tests/dialog.rs`, `tests/menu.rs` and `tests/chrome_goldens.rs`.

#![allow(dead_code)]

pub mod scenes;

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::widgets::table::{Align, Column as TableCol, TableModel};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, App, Event, EventCx,
    Handled, Key, LayoutCx, MenuEntry, MenuSpec, Mods, NodeId, NodeIdMap, PaintCx, Role, Size,
    States, Widget,
};

pub fn key(k: Key, mods: Mods) -> Event {
    Event::Key {
        key: k,
        mods,
        down: true,
    }
}

pub fn id(ids: &mut NodeIdMap, k: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(k))
}

pub fn node_by_role(app: &App, role: Role) -> NodeId {
    app.a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.role == role)
        .unwrap()
        .id
}

pub fn node_by_name(app: &App, name: &str) -> NodeId {
    app.a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.name == name)
        .unwrap()
        .id
}

pub fn two_cols() -> Vec<TableCol> {
    vec![
        TableCol {
            title: "Date".into(),
            width: 120.0,
            min_width: 40.0,
            align: Align::Left,
            sortable: true,
        },
        TableCol {
            title: "Amount".into(),
            width: 140.0,
            min_width: 40.0,
            align: Align::Right,
            sortable: true,
        },
    ]
}

pub struct SmallModel;
impl TableModel for SmallModel {
    fn rows(&self) -> usize {
        2
    }
    fn revision(&self) -> u64 {
        1
    }
    fn row_key(&self, row: usize) -> u64 {
        row as u64 + 1
    }
    fn cell(&self, row: usize, col: usize) -> String {
        format!("r{row}c{col}")
    }
    fn sort(&mut self, _: usize, _: bool) {}
}

pub fn menu_item(id: u32, title: &str, enabled: bool) -> MenuEntry {
    MenuEntry::Item {
        id,
        title: title.into(),
        key: None,
        enabled,
    }
}

pub fn check_item(id: u32, title: &str, checked: bool) -> MenuEntry {
    MenuEntry::CheckItem {
        id,
        title: title.into(),
        key: None,
        enabled: true,
        checked,
    }
}

pub fn radio_item(id: u32, title: &str, checked: bool) -> MenuEntry {
    MenuEntry::RadioItem {
        id,
        title: title.into(),
        key: None,
        enabled: true,
        checked,
    }
}

pub fn sample_menu_spec() -> MenuSpec {
    let sub = MenuSpec {
        items: vec![
            menu_item(10, "PSBT file", true),
            menu_item(11, "QR code", true),
        ],
    };
    MenuSpec {
        items: vec![
            menu_item(1, "Copy address", true),
            MenuEntry::Separator,
            menu_item(2, "Disabled", false),
            check_item(3, "Freeze coin", true),
            radio_item(4, "Sort newest", true),
            MenuEntry::Submenu {
                title: "Export".into(),
                spec: sub,
            },
        ],
    }
}

pub struct CmdReceiver {
    pub id: NodeId,
    pub disabled: bool,
    pub received: Rc<RefCell<Vec<u32>>>,
}

impl Widget for CmdReceiver {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        Size::new(120.0, 32.0)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) {
            return Handled::No;
        }
        if let Event::MenuCommand(c) = *ev {
            self.received.borrow_mut().push(c);
            return Handled::Yes;
        }
        Handled::No
    }
    fn focusable(&self) -> bool {
        !self.disabled
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let sz = Size::new(120.0, 32.0);
        let mut n = A11yNode::new(self.id, Role::Button, "Opener", b.bounds(sz));
        if self.disabled {
            n.states.insert(States::DISABLED);
        } else {
            n.states.insert(States::FOCUSABLE);
            n.actions.focus = true;
        }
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
