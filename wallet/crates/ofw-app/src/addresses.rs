mod grid;

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{
    Announcement, Button, Dialog, DialogKind, Label, MenuEntry, MenuLayer, MenuSpec, NodeId, Point,
    Row, Theme, Widget,
};

use crate::payment_code::{groups, short};
use crate::receive::Receive;
use crate::workspace::{child, page};
use crate::{Address, AddressState, Issuance};

const COPY: u32 = 1;
const READ: u32 = 2;
const INSPECT: u32 = 3;
const GAP: f32 = 12.0;
const LOOKUP: &str = "Copy used address";
const WARNING: &str = concat!(
    "This address has already been used. ",
    "Reusing it links payments and puts more funds under the same exposed key. ",
    "Copy it only to look up a payment."
);

#[derive(Default)]
pub(crate) struct Lookup {
    popup: Rc<Cell<Option<(usize, Point)>>>,
    target: Option<u64>,
    dismiss: Rc<Cell<bool>>,
    warning: Option<u64>,
    inspect: Option<u64>,
    confirm: Rc<Cell<Option<u64>>>,
    pub announcement: Option<Announcement>,
}

impl Lookup {
    pub fn changed(&self, layer: &mut MenuLayer, book: &Issuance, index: u32) {
        let Some(table) = child::<Table>(layer.background_mut()) else {
            return;
        };
        if let Some(record) = book.get(crate::Chain::Receive, index) {
            grid::update(table, record);
        }
    }

    pub fn layer(&self, receive: &Receive, theme: &Theme) -> MenuLayer {
        if !receive.signet {
            return MenuLayer::new(page(
                "Addresses",
                "Only available on signet in this demo.".into(),
                theme.wait,
            ));
        }
        let popup = self.popup.clone();
        let table = receive
            .readers
            .table(grid::table(&receive.book))
            .relayout_on_input(true)
            .on_context_menu(move |row, at| popup.set(Some((row, at))));
        let count = receive.book.addresses().count();
        let summary = format!("{count} issued   /   Used addresses are for lookup only.");
        let body = page("Addresses", summary, theme.muted_text).push_flex(1.0, table);
        MenuLayer::new(body)
    }

    pub fn sync(&mut self, layer: &mut MenuLayer, book: &Issuance, origin: Point) {
        let Some(table) = child::<Table>(layer.background_mut()) else {
            return;
        };
        let opener = table.id();
        if let Some((row, at)) = self.popup.take() {
            let key = table.model().row_key(row);
            let Some(a) = book.by_key(key) else {
                return;
            };
            self.target = Some(key);
            let anchor = at.offset(-origin.x, -origin.y);
            let spec = menu(a, single(table, key));
            layer.open_at_with_focus("Address actions", spec, anchor, Some(opener), Some(opener));
        }
    }

    // Menu commands arrive before layout. Publish speech in that same event,
    // and wait for layout to install a warning without changing the event path.
    pub fn command(&mut self, layer: &mut MenuLayer, book: &Issuance) -> Option<Announcement> {
        let command = layer.take_command()?;
        let key = self.target.take()?;
        let table = child::<Table>(layer.background_mut())?;
        if command.opener != Some(table.id()) || !single(table, key) {
            return None;
        }
        let a = book.by_key(key)?;
        match command.command_id {
            INSPECT => self.inspect = Some(key),
            READ => return Some(Announcement::polite(groups(a.address))),
            COPY if matches!(a.state, AddressState::Used | AddressState::Reused) => {
                self.warning = Some(key)
            }
            _ => {}
        }
        None
    }

    pub fn sheet(&mut self, layer: &mut MenuLayer, book: &Issuance) -> Option<Sheet> {
        if self.dismiss.replace(false) {
            return Some(Sheet::Close);
        }
        let table = child::<Table>(layer.background_mut())?;
        if let Some(key) = self.inspect.take() {
            return Some(self.inspect(table.id(), book.by_key(key)?));
        }
        let key = self.warning.take()?;
        Some(self.warn(table.id(), retired(book, key)?))
    }

    pub fn confirmed(
        &self,
        layer: &mut MenuLayer,
        book: &Issuance,
        opener: NodeId,
    ) -> Option<ofw_ui::AppEffect> {
        let key = self.confirm.take()?;
        let table = child::<Table>(layer.background_mut())?;
        if opener != table.id() || !single(table, key) {
            return None;
        }
        let address = retired(book, key)?.address;
        Some(ofw_ui::AppEffect::Clipboard(address.into()))
    }

    fn inspect(&self, opener: NodeId, a: &Address) -> Sheet {
        let dismiss = self.dismiss.clone();
        let done = Button::new("Done").on_press(move |button, cx| {
            dismiss.set(true);
            cx.request_layout(button);
        });
        let address = crate::payment_code::ReceivingAddress::lookup(a.address);
        let content = ofw_ui::Column::new().gap(GAP).push(address).push(done);
        Sheet::Open {
            opener,
            title: grid::index(a),
            warning: false,
            content,
        }
    }

    fn warn(&self, opener: NodeId, a: &Address) -> Sheet {
        let label = format!("{}   /   {}", grid::index(a), short(a.address));
        let content = ofw_ui::Column::new()
            .gap(GAP)
            .push(Label::new(label))
            .push(self.buttons(a.key()));
        Sheet::Open {
            opener,
            title: "Copy a used address?".into(),
            warning: true,
            content,
        }
    }

    fn buttons(&self, key: u64) -> Row {
        let selected = self.confirm.clone();
        let cancel = self.dismiss.clone();
        let confirm = self.dismiss.clone();
        let cancel = Button::new("Cancel").primary().on_press(move |button, cx| {
            cancel.set(true);
            cx.request_layout(button);
        });
        let confirm = Button::new(LOOKUP).on_press(move |button, cx| {
            selected.set(Some(key));
            confirm.set(true);
            cx.request_layout(button);
        });
        Row::new().gap(GAP).push(cancel).push(confirm)
    }
}

// Keyboard focus can be on the first row before any explicit selection.
fn single(table: &Table, key: u64) -> bool {
    table.selection_count() == 0 || table.single_selected_key() == Some(key)
}

fn retired(book: &Issuance, key: u64) -> Option<&Address> {
    book.by_key(key)
        .filter(|a| matches!(a.state, AddressState::Used | AddressState::Reused))
}

fn menu(a: &Address, single: bool) -> MenuSpec {
    let item = |id, title: &str| MenuEntry::Item {
        id,
        title: title.into(),
        key: None,
        enabled: single,
    };
    let mut items = Vec::new();
    if matches!(a.state, AddressState::Used | AddressState::Reused) {
        items.push(item(COPY, LOOKUP));
    }
    items.push(item(READ, "Read as character groups"));
    items.push(item(INSPECT, "Inspect address"));
    MenuSpec { items }
}

// Use the full window so the warning and Cancel fit together at double text.
pub(crate) enum Sheet {
    Close,
    Open {
        opener: NodeId,
        title: String,
        warning: bool,
        content: ofw_ui::Column,
    },
}
impl Sheet {
    pub fn apply(self, dialog: &mut Dialog) {
        let Self::Open {
            opener,
            title,
            warning,
            content,
        } = self
        else {
            dialog.close();
            return;
        };
        if warning {
            dialog.set_header(DialogKind::Alert, title, WARNING, false);
        } else {
            dialog.set_header(DialogKind::Standard, title, "Address for lookup only", true);
        }
        dialog.set_content(content);
        dialog.open_from(Some(opener));
    }
}
