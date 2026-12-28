mod details;
mod model;
pub(crate) use model::Line as DeviceLine;
mod refresh;
use crate::{Signer, SignerState, SignerTransport};
use details::{Details, Page};
use ofw_ui::widgets::dialog::ScrollPane;
use ofw_ui::{
    Button, Column, CrossAlign, Dialog, DialogKind, Label, MenuLayer, NodeId, Padding, Row,
    SignerTile, TextStyle, Theme, Widget,
};
use std::{cell::Cell, collections::BTreeMap, rc::Rc};

const GAP: f32 = 8.;
const MARGIN: f32 = 16.;
const LINE_GAP: f32 = 3.;

#[derive(Clone, Copy)]
enum Demo {
    Add,
    Health,
    Address,
}

impl Demo {
    fn name(self) -> &'static str {
        match self {
            Self::Add => "Add signer",
            Self::Health => "Health check",
            Self::Address => "Check an address",
        }
    }

    fn message(self) -> &'static str {
        match self {
            Self::Add => "Phase 3 brings signer pairing.",
            Self::Health => "Phase 3 brings signer health checks.",
            Self::Address => "Phase 3 lets you check an address on a signer.",
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Explain(Demo),
    Details(u16, Page),
    Close,
}

#[derive(Clone, Copy)]
struct Card {
    group: NodeId,
    details: NodeId,
}

impl Card {
    fn new() -> Self {
        Self {
            group: NodeId::next(),
            details: NodeId::next(),
        }
    }
}

pub(crate) struct Directory {
    pub(crate) signers: Vec<Signer>,
    pub(crate) consistent: bool,
    cards: BTreeMap<u16, Card>,
    confirmed: std::collections::BTreeSet<u64>,
    add: NodeId,
    health: NodeId,
    address: NodeId,
    pending: Rc<Cell<Option<Action>>>,
}

impl Directory {
    pub fn new(mut signers: Vec<Signer>) -> Self {
        let consistent = filter_roster(&mut signers);
        let cards = signers.iter().map(|s| (s.slot, Card::new())).collect();
        Self {
            confirmed: Default::default(),
            signers,
            consistent,
            cards,
            add: NodeId::next(),
            health: NodeId::next(),
            address: NodeId::next(),
            pending: Default::default(),
        }
    }

    pub fn dots(&self) -> Vec<ofw_ui::SignerStatusDot> {
        self.signers
            .iter()
            .map(|s| ofw_ui::SignerStatusDot {
                slot: s.slot,
                name: s.name.clone(),
                presence: s.state.presence(),
            })
            .collect()
    }

    pub fn layer(&self, theme: &Theme) -> MenuLayer {
        let top = Row::new()
            .align(CrossAlign::Center)
            .push_flex(1., crate::workspace::heading("Signers"))
            .push(self.demo(Demo::Add).primary());
        let mut page = Column::new()
            .padding(Padding::xy(MARGIN, GAP))
            .gap(GAP)
            .push(top);
        if self.signers.is_empty() {
            page = page
                .push(Label::new("No signers yet").style(TextStyle::Strong))
                .push(Label::new("Choose Add signer to pair a device.").muted());
        } else {
            for signer in &self.signers {
                page = page.push(self.tile(signer, theme));
            }
            let actions = Row::new()
                .gap(GAP)
                .push(self.demo(Demo::Health))
                .push(self.demo(Demo::Address));
            page = page.push(actions);
        }
        MenuLayer::new(ScrollPane::intrinsic(page).reveal_groups())
    }

    fn tile(&self, s: &Signer, theme: &Theme) -> impl Widget {
        let card = self.cards[&s.slot];
        let details = self
            .button("Details", Action::Details(s.slot, Page::Identity))
            .description(&format!("Signer {}", s.slot))
            .with_id(card.details);
        let mut lines = Column::new()
            .gap(LINE_GAP)
            .push(model::Line::new(s, theme))
            .push(step(s, theme));
        let status = Label::new(s.backup.text());
        lines = lines.push(if s.backup == crate::BackupStatus::Confirmed {
            status.muted()
        } else {
            status.color(theme.wait)
        });
        SignerTile::overview(s.slot, name(s), lines, details).with_id(card.group)
    }

    fn demo_id(&self, demo: Demo) -> NodeId {
        match demo {
            Demo::Add => self.add,
            Demo::Health => self.health,
            Demo::Address => self.address,
        }
    }

    fn demo(&self, demo: Demo) -> Button {
        self.button(demo.name(), Action::Explain(demo))
            .with_id(self.demo_id(demo))
    }

    fn button(&self, title: &str, action: Action) -> Button {
        let pending = self.pending.clone();
        Button::new(title).on_press(move |button, cx| {
            pending.set(Some(action));
            cx.request_layout(button);
        })
    }

    pub fn sheet(&self) -> Option<Sheet> {
        match self.pending.take()? {
            Action::Close => Some(Sheet::Close),
            Action::Explain(demo) => Some(Sheet::Open {
                opener: self.demo_id(demo),
                title: demo.name().into(),
                summary: demo.message().into(),
                body: Column::new().push(self.button("Done", Action::Close)),
            }),
            Action::Details(slot, page) => {
                let signer = self.signers.iter().find(|s| s.slot == slot)?;
                Some(Details::new(self, signer).sheet(page))
            }
        }
    }
}

pub(crate) fn name(s: &Signer) -> &str {
    if s.has_valid_name() {
        &s.name
    } else {
        "Invalid name"
    }
}

fn step(s: &Signer, theme: &Theme) -> Label {
    match s.state {
        SignerState::Ready => Label::new("Ready").color(theme.ok),
        SignerState::Waiting => Label::new("Waiting").color(theme.wait),
        SignerState::AskedOverNostr => Label::new("Asked over Nostr").color(theme.wait),
        SignerState::Offline => Label::new(match s.kind {
            SignerTransport::Usb => "Plug in",
            SignerTransport::Qr => "Scan its code",
            SignerTransport::File => "Open a file",
            SignerTransport::Nostr => "Offline",
        }),
    }
}

pub(crate) enum Sheet {
    Close,
    Open {
        opener: NodeId,
        title: String,
        summary: String,
        body: Column,
    },
}

impl Sheet {
    pub fn apply(self, host: &mut Dialog) {
        match self {
            Self::Close => {
                host.close();
            }
            Self::Open {
                opener,
                title,
                summary,
                body,
            } => {
                host.set_header(DialogKind::Standard, title, summary, true);
                host.set_content(body);
                host.open_from(Some(opener));
            }
        }
    }
}

pub(crate) fn unique_device() -> impl FnMut(&Signer) -> bool {
    use std::collections::BTreeSet;
    let (mut slots, mut devices) = (BTreeSet::new(), BTreeSet::new());
    move |s| s.slot != 0 && slots.insert(s.slot) && devices.insert(s.device_id)
}
fn filter_roster(signers: &mut Vec<Signer>) -> bool {
    let count = signers.len();
    signers.retain(unique_device());
    count == signers.len()
}
impl Directory {
    // Keep valid cards inspectable, but never authorize a filtered roster.
    pub fn participants(&self) -> &[Signer] {
        if self.consistent {
            &self.signers
        } else {
            &[]
        }
    }
}
