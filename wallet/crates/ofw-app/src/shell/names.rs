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
    selected: usize,
    outpoint: Item,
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
            selected: WALLET,
            summary,
            source: opener,
            opener,
            status: prior.map_or_else(NodeId::next, |n| n.status),
            outpoint: Item {
                title: "Selected outpoint".into(),
                raw: String::new(),
                presence: "",
            },
            pending: Default::default(),
        }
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
        self.source = opener;
        self.outpoint.raw = crate::outpoint::validated(raw).into();
        self.selected = self.items.len();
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
                self.selected = index;
                self.show(host, false, 0);
            }
            Some(Action::Show(points, page)) => self.show(host, points, page),
            Some(Action::Status(first)) => self.picker(host, first),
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
        let item = self.items.get(self.selected).unwrap_or(&self.outpoint);
        let page = LabelPage::new(&item.raw, points, index);
        let pages = page.pages();
        let nav = self.navigation(points, index, pages);
        let position = format!("Page {} of {pages}", index + 1);
        host.set_header(DialogKind::Standard, &item.title, position, true);
        host.set_content(Column::new().gap(GAP).push(nav).push(page));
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
    for signer in &w.signers {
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
    let height = w.sync.height;
    let state = match w.sync.state {
        crate::SyncState::Offline => format!("Offline at block {height}"),
        crate::SyncState::Current => format!("Connected at block {height}"),
        crate::SyncState::Syncing { target } => format!("Syncing block {height} of {target}"),
    };
    format!("{state}. {} waiting on Nostr.", w.nostr_waiting)
}
