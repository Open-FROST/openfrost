use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{
    Button, CrossAlign, Label, MenuEntry, MenuLayer, MenuSpec, NodeId, Point, Row, SortDirection,
    Widget,
};

use crate::coins::Output;
use crate::grid::Records;
use crate::workspace::child;

const TOGGLE: u32 = 1;
const FOOTER_GAP: f32 = 12.0;
const HINT: &str = "Select one coin to freeze or unfreeze it.";

#[derive(Clone, Copy, PartialEq)]
struct Target {
    key: usize,
    frozen: bool,
}

impl Target {
    fn name(self) -> &'static str {
        if self.frozen {
            "Unfreeze"
        } else {
            "Freeze"
        }
    }
}

#[derive(Default)]
pub(crate) struct Actions {
    press: Rc<Cell<Option<Target>>>,
    popup: Rc<Cell<Option<(usize, Point)>>>,
    menu_target: Option<Target>,
    displayed: Option<Target>,
}

impl Actions {
    pub fn bind(&self, table: Table) -> Table {
        let popup = self.popup.clone();
        table
            .relayout_on_input(true)
            .on_context_menu(move |row, at| popup.set(Some((row, at))))
    }

    pub fn footer(&self) -> Row {
        Row::new()
            .align(CrossAlign::Center)
            .gap(FOOTER_GAP)
            .push_flex(1.0, Label::new(HINT).muted())
            .push(self.button(None))
    }

    fn button(&self, target: Option<Target>) -> Button {
        let press = self.press.clone();
        Button::new(target.map_or("Freeze", Target::name))
            .disabled(target.is_none())
            .on_press(move |button, cx| {
                press.set(target);
                cx.request_layout(button);
            })
    }

    pub fn sync(&mut self, layer: &mut MenuLayer, coins: &Records<Output>, origin: Point) {
        let command = layer.take_command();
        let Some(table) = child::<Table>(layer.background_mut()) else {
            return;
        };
        let opener = table.id();
        let mut target = selected(table, coins);
        let request = if command.is_some_and(|c| c.opener == Some(opener) && c.command_id == TOGGLE)
        {
            self.menu_target.take()
        } else {
            self.press.take()
        };
        if let Some(command) = request.filter(|&r| Some(r) == target) {
            toggle(table, coins, command);
            target = selected(table, coins);
        }
        if let Some((row, at)) = self.popup.take() {
            let key = table.model().row_key(row);
            self.menu_target = target.filter(|t| t.key as u64 == key);
            let anchor = at.offset(-origin.x, -origin.y);
            self.open(layer, opener, anchor);
        }
        self.refresh(layer, target, coins);
    }

    fn refresh(&mut self, layer: &mut MenuLayer, target: Option<Target>, coins: &Records<Output>) {
        if self.displayed == target {
            return;
        }
        let Some(footer) = layer.background_mut().children_mut().pop() else {
            return;
        };
        if let Some(label) = child::<Label>(footer) {
            let text = target.map_or(HINT, |t| coins.rows[t.key].coin.outpoint.as_str());
            label.set_text(text);
        }
        if let Some(button) = child::<Button>(footer) {
            // A new selection must cancel any pointer capture held by the old coin.
            let next = self.button(target);
            *button = if self.displayed.map(|t| t.key) == target.map(|t| t.key) {
                next.with_id(button.id())
            } else {
                next
            };
        }
        self.displayed = target;
    }

    fn open(&self, layer: &mut MenuLayer, opener: NodeId, at: Point) {
        let item = MenuEntry::Item {
            id: TOGGLE,
            title: self
                .menu_target
                .map_or("Select one coin", Target::name)
                .into(),
            enabled: self.menu_target.is_some(),
            key: None,
        };
        let spec = MenuSpec { items: vec![item] };
        layer.open_at_with_focus("Coin actions", spec, at, Some(opener), Some(opener));
    }
}

fn selected(table: &Table, coins: &Records<Output>) -> Option<Target> {
    let keys = table.selected_keys();
    let [key] = *keys.as_slice() else { return None };
    let key = usize::try_from(key).ok()?;
    let frozen = coins.rows.get(key)?.frozen.get();
    Some(Target { key, frozen })
}

fn toggle(table: &mut Table, coins: &Records<Output>, target: Target) {
    coins.rows[target.key].frozen.set(!target.frozen);
    coins.changed();
    if let Some((col, direction)) = table.sort_state() {
        table
            .model_mut()
            .sort(col, direction == SortDirection::Ascending);
    }
}
