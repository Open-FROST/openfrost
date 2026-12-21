use crate::workspace::child;
use ofw_ui::widgets::table::{Table, MAX_COLUMN_WIDTH};
use ofw_ui::{ColumnWidthDialog, Dialog, DialogKind, NodeId, Widget};
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(super) struct Widths {
    bound: Option<NodeId>,
    pending: Rc<Cell<Option<Edit>>>,
}

#[derive(Clone, Copy)]
enum Edit {
    Open(usize, f32),
    Set(NodeId, usize, f32),
    Cancel,
}

impl Widths {
    pub fn bind(&mut self, root: &mut dyn Widget) {
        let Some(table) = child::<Table>(root) else {
            return;
        };
        if self.bound == Some(table.id()) {
            return;
        }
        self.bound = Some(table.id());
        let pending = self.pending.clone();
        table.set_header_width_request(move |col, width| pending.set(Some(Edit::Open(col, width))));
    }

    pub fn run(&self, host: &mut Dialog) {
        let Some(edit) = self.pending.take() else {
            return;
        };
        match edit {
            Edit::Open(col, width) => self.open(host, col, width),
            Edit::Cancel => {
                host.close();
            }
            Edit::Set(id, col, width) => {
                // Payment updates can replace the table behind the sheet.
                if let Some(table) = child::<Table>(host.background_mut()).filter(|t| t.id() == id)
                {
                    table.set_column_width_points(col, width);
                }
                host.close();
            }
        }
    }

    fn open(&self, host: &mut Dialog, col: usize, width: f32) {
        let Some(table) = child::<Table>(host.background_mut()) else {
            return;
        };
        let (id, opener) = (table.id(), table.header_row_id());
        let Some(column) = table.column(col) else {
            return;
        };
        let set = self.pending.clone();
        let close = self.pending.clone();
        let editor = ColumnWidthDialog::new(&column.title, width.max(column.min_width.ceil()))
            .with_validator(crate::screen, ofw_wallet::INPUT_DECODERS)
            .with_range(column.min_width.ceil(), MAX_COLUMN_WIDTH)
            .on_confirm(move |caller, next, cx| {
                set.set(Some(Edit::Set(id, col, next)));
                cx.request_layout(caller);
            })
            .on_cancel(move |caller, cx| {
                close.set(Some(Edit::Cancel));
                cx.request_layout(caller);
            });
        host.set_header(DialogKind::Standard, "Set column width", "", false);
        host.set_content(editor);
        host.open_from(Some(opener));
    }
}
