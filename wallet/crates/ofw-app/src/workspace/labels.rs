use super::*;
use ofw_ui::{widgets::table::Table, Button};

type Request = (NodeId, String, String, bool);

#[derive(Default)]
pub(crate) struct Readers {
    pending: Rc<Cell<Option<Request>>>,
    row: Rc<Cell<Option<usize>>>,
}

impl Readers {
    pub fn button(&self, name: impl Into<String>, title: impl Into<String>, raw: &str) -> Button {
        self.reader(name, title, raw, false)
    }
    pub fn address(&self, name: String, title: &str, raw: &str) -> Button {
        self.reader(name, title, raw, true)
    }
    fn reader(
        &self,
        name: impl Into<String>,
        title: impl Into<String>,
        raw: &str,
        address: bool,
    ) -> Button {
        let title = title.into();
        let raw = raw.to_owned();
        let pending = self.pending.clone();
        Button::new(name).on_press(move |button, cx| {
            pending.set(Some((button.id(), title.clone(), raw.clone(), address)));
            cx.request_layout(button);
        })
    }
    pub fn table(&self, table: Table) -> Table {
        let row = self.row.clone();
        table
            .relayout_on_input(true)
            .on_activate(move |i| row.set(Some(i)))
    }
    pub fn take(&self) -> Option<Request> {
        self.pending.take()
    }
}

impl Workspace {
    pub fn read_label(&mut self) -> Option<Request> {
        if self.current == Some(Page::Send) {
            return self.flow.readers.take();
        }
        let readers = &self.receive.readers;
        if let Some(request) = readers.take() {
            return Some(request);
        }
        let row = readers.row.take()?;
        let table = child::<Table>(self.layer.background_mut())?;
        if row >= table.model().rows() {
            return None;
        }
        let key = table.model().row_key(row);
        let id = table.id();
        self.record_label(id, key)
    }
    fn record_label(&self, id: NodeId, key: u64) -> Option<Request> {
        let (title, label) = match self.current? {
            Page::Transactions => (
                "Transaction label",
                &self.history.rows.get(self.history.slot(key)?)?.label,
            ),
            Page::Coins => (
                "Coin label",
                &self.coins.rows.get(self.coins.slot(key)?)?.coin.label,
            ),
            Page::Addresses => ("Address label", &self.receive.book.by_key(key)?.label),
            _ => return None,
        };
        Some((
            id,
            title.into(),
            label.clone().unwrap_or_else(|| "No label".into()),
            false,
        ))
    }
}
