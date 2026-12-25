//! Reveal only the widget that published the focused stop.

use super::*;
use crate::app_route::child_of;
use crate::widgets::table::Table;
use crate::{Menu, SideRail};
use std::any::Any;

impl Turn<'_> {
    pub(crate) fn reveal_composite(&self, root: &mut dyn Widget, stop: Option<NodeId>) -> bool {
        let Some(focused) = stop else {
            return false;
        };
        let records = &self.build.records;
        let Some(index) = records.publisher(focused) else {
            return false;
        };
        let mut widget = root;
        for pair in records.path(index).windows(2) {
            let Some(child) = child_of(widget, records, pair[0], pair[1]) else {
                return false;
            };
            widget = child;
        }
        let publisher = widget as &mut dyn Any;
        if let Some(menu) = publisher.downcast_mut::<Menu>() {
            return menu.reveal_entry();
        }
        if let Some(rail) = publisher.downcast_mut::<SideRail>() {
            return rail.reveal_entry();
        }
        if let Some(table) = publisher.downcast_mut::<Table>() {
            return self.reveal_table(table, focused);
        }
        false
    }

    fn reveal_table(&self, table: &mut Table, focused: NodeId) -> bool {
        if self.ids.resolve_live(table.id()) == focused {
            return table.reveal_body();
        }
        self.ids.resolve_live(table.header_row_id()) == focused && table.reveal_header()
    }
}
