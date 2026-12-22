use ofw_ui::widgets::label::LabelPage;
use ofw_ui::{Button, Column, Dialog, DialogKind, NodeId, Row};
use std::{cell::Cell, rc::Rc};
const GAP: f32 = 8.0;

#[derive(Clone, Copy)]
enum Action {
    Select(usize),
    Status(usize),
    Show(bool, usize),
    Close,
}

#[derive(Clone, PartialEq)]
struct Item {
    title: String,
    raw: String,
    presence: &'static str,
}

const WALLET: usize = 0;
const BACKEND: usize = 1;
const PER_PAGE: usize = 4;
pub(crate) struct Names {
    items: Vec<Item>,
    selected: Option<usize>,
    outpoint: Item,
    address: bool,
    source: NodeId,
    status: NodeId,
    summary: String,
    pub opener: NodeId,
    pending: Rc<Cell<Option<Action>>>,
}

impl Names {
    pub fn new(w: &crate::WalletSnapshot, prior: Option<&Self>) -> Self {
        let opener = prior.map_or_else(NodeId::next, |n| n.opener);
        let items = items(w);
        let summary = summary(w);
        Self {
            items,
            selected: None,
            summary,
            source: opener,
            opener,
            status: prior.map_or_else(NodeId::next, |n| n.status),
            address: false,
            outpoint: Item {
                title: "Selected outpoint".into(),
                raw: String::new(),
                presence: "",
            },
            pending: Default::default(),
        }
    }
    pub fn retain_dialog(&mut self, old: &Self, opener: NodeId) -> bool {
        if opener != self.opener && opener != self.status {
            return false;
        }
        if let Some(index) = old.selected {
            let Some(previous) = old.items.get(index) else {
                return false;
            };
            // Titles are fixed words or the wallet slot. Two different
            // slots can have the same nickname.
            self.selected = self
                .items
                .iter()
                .position(|item| item.title == previous.title && item.raw == previous.raw);
            if self.selected.is_none() {
                return false;
            }
        } else if self.items != old.items || self.summary != old.summary {
            // Picker buttons hold indexes into this exact list.
            return false;
        }
        self.source = opener;
        self.pending = old.pending.clone();
        true
    }

    pub fn reading(&self, id: NodeId) -> bool {
        self.source == id && self.selected == Some(self.items.len())
    }
    pub fn retain_reader(&mut self, old: &Self, id: NodeId) -> bool {
        if old.source != id || old.selected != Some(old.items.len()) {
            return false;
        }
        self.source = id;
        self.selected = Some(self.items.len());
        self.address = old.address;
        self.outpoint = old.outpoint.clone();
        self.pending = old.pending.clone();
        true
    }
    pub fn opener(&self) -> Button {
        self.button("Name", Action::Select(WALLET))
            .with_id(self.opener)
    }
    pub fn status(&self, bar: ofw_ui::StatusBar) -> ofw_ui::StatusBar {
        // Keep space for the full-size code, the action row and focus margins.
        const WORKSPACE: f32 = 244.0;
        let pending = self.pending.clone();
        bar.with_id(self.status).on_details(WORKSPACE, move || {
            pending.set(Some(Action::Status(BACKEND)))
        })
    }

    fn button(&self, name: &str, action: Action) -> Button {
        let pending = self.pending.clone();
        Button::new(name).on_press(move |button, cx| {
            pending.set(Some(action));
            cx.request_layout(button);
        })
    }

    pub fn inspect(&mut self, opener: NodeId, raw: &str) {
        self.inspect_text(
            opener,
            "Selected outpoint".into(),
            crate::outpoint::validated(raw).into(),
        );
    }
    pub fn inspect_text(&mut self, opener: NodeId, title: String, raw: String) {
        self.inspect_reader(opener, title, raw, false);
    }
    pub fn inspect_reader(&mut self, opener: NodeId, title: String, raw: String, address: bool) {
        self.address = address;
        self.source = opener;
        self.outpoint.title = title;
        self.outpoint.raw = raw;
        self.selected = Some(self.items.len());
        self.pending.set(Some(Action::Show(false, 0)));
    }

    pub fn run(&mut self, host: &mut Dialog) {
        match self.pending.take() {
            Some(Action::Select(index)) => {
                self.source = if index == WALLET {
                    self.opener
                } else {
                    self.status
                };
                self.selected = Some(index);
                self.show(host, false, 0);
            }
            Some(Action::Show(points, page)) => self.show(host, points, page),
            Some(Action::Status(first)) => {
                self.selected = None;
                self.picker(host, first);
            }
            Some(Action::Close) => {
                host.close();
            }
            None => {}
        }
    }
    fn picker(&self, host: &mut Dialog, first: usize) {
        let mut body = Column::new().gap(GAP);
        for (i, item) in self.items.iter().enumerate().skip(first).take(PER_PAGE) {
            let button = self.button(&item.title, Action::Select(i));
            body = if item.presence.is_empty() {
                body.push(button)
            } else {
                body.push(
                    Row::new()
                        .gap(GAP)
                        .align(ofw_ui::CrossAlign::Center)
                        .push(button)
                        .push(ofw_ui::Label::new(item.presence)),
                )
            };
        }
        let mut nav = Row::new().gap(GAP);
        if first > BACKEND {
            nav = nav.push(self.button("Previous", Action::Status(first - PER_PAGE)));
        }
        if first + PER_PAGE < self.items.len() {
            nav = nav.push(self.button("Next", Action::Status(first + PER_PAGE)));
        }
        host.set_header(DialogKind::Standard, "Wallet status", &self.summary, true);
        host.set_content(body.push(nav.push(self.button("Done", Action::Close))));
        host.open_from(Some(self.status));
    }
    fn show(&self, host: &mut Dialog, points: bool, index: usize) {
        let item = self
            .selected
            .and_then(|i| self.items.get(i))
            .unwrap_or(&self.outpoint);
        let page = LabelPage::new(&item.raw, points, index);
        let pages = page.pages();
        let nav = self.navigation(points, index, pages);
        let position = format!("Page {} of {pages}", index + 1);
        host.set_header(DialogKind::Standard, &item.title, position, true);
        let body = Column::new().gap(GAP).push(nav);
        if self.address && self.reading(self.source) && !points {
            host.set_content(
                body.push(crate::receive::read_button(&item.raw))
                    .push(crate::payment_code::ReceivingAddress::lookup(&item.raw)),
            );
        } else {
            host.set_content(body.push(page));
        }
        host.open_from(Some(self.source));
    }
    fn navigation(&self, points: bool, index: usize, pages: usize) -> Row {
        let mode = if points {
            "Sanitized text"
        } else {
            "Code points"
        };
        Row::new()
            .gap(GAP)
            .push(
                self.button("Previous", Action::Show(points, index.saturating_sub(1)))
                    .disabled(index == 0),
            )
            .push(
                self.button("Next", Action::Show(points, index + 1))
                    .disabled(index + 1 == pages),
            )
            .push(self.button(mode, Action::Show(!points, 0)))
            .push(self.button("Done", Action::Close))
    }
}

fn items(w: &crate::WalletSnapshot) -> Vec<Item> {
    let mut list = vec![
        Item {
            title: "Wallet name".into(),
            raw: w.name.clone(),
            presence: "",
        },
        Item {
            title: "Backend".into(),
            raw: w.sync.backend.clone(),
            presence: "",
        },
    ];
    let mut unique = crate::signers::unique_device();
    for signer in w.signers.iter().filter(|s| unique(s)) {
        let slot = signer.slot;
        list.push(Item {
            title: format!("Signer {slot}"),
            raw: signer.name.clone(),
            presence: signer.state.presence().word(),
        });
    }
    list
}
fn summary(w: &crate::WalletSnapshot) -> String {
    let height = ofw_ui::format_grouped_u64(w.sync.height);
    let state = match w.sync.state {
        crate::SyncState::Offline => "Offline".into(),
        crate::SyncState::Current => format!("Connected at block {height}"),
        crate::SyncState::Syncing { target } => format!(
            "Syncing block {height} of {}",
            ofw_ui::format_grouped_u64(target)
        ),
    };
    format!("{state}. {} waiting on Nostr.", w.nostr_waiting)
}
