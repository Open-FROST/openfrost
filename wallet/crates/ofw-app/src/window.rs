use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    App, AppEffect, BackendStatus, Column, Header, NodeId, RailItem, Row, SideRail,
    SignerStatusDot, Size, StatusBar, Theme, Widget,
};

use crate::coins::missing;
use crate::receive::Receive;
use crate::workspace::{child, Workspace};
use crate::Issuance;
use crate::{SyncState, SyncStatus, WalletSnapshot};

/// Native and accessible window title.
pub const TITLE: &str = "OpenFROST Wallet";
/// Initial content size in logical points.
pub const WINDOW_SIZE: Size = Size::new(960.0, 600.0);
/// Leave room for a signed supply-limit amount and the complete address
/// reuse warning on a frozen coin.
pub const MIN_SIZE: Size = Size::new(840.0, 460.0);

/// Start on Transactions with the rail focused. No input leaves this window.
pub fn wallet(snapshot: WalletSnapshot) -> App {
    let (root, rail) = window(snapshot);
    let mut app = App::new(Box::new(root), Theme::light()).with_title(TITLE);
    app.resize(WINDOW_SIZE, 1.0);
    let _ = app.set_focus(Some(rail));
    app
}

/// Refresh this demo wallet. The window retains its issued indexes and
/// retirements and resets the page, selection and local freezes. Use a
/// separate window for a different wallet. Apply the returned effects.
#[must_use]
pub fn replace_snapshot(app: &mut App, mut snapshot: WalletSnapshot) -> Vec<AppEffect> {
    if let Some(previous) = history(app.root()) {
        snapshot.issuance.retain_history(previous);
    }
    let (root, rail) = window(snapshot);
    let mut effects = app.set_root(Box::new(root));
    effects.extend(app.set_focus(Some(rail)).1);
    effects
}

fn history(root: &dyn Widget) -> Option<&Issuance> {
    if let Some(workspace) = (root as &dyn std::any::Any).downcast_ref::<Workspace>() {
        return Some(&workspace.receive.book);
    }
    root.children().into_iter().find_map(history)
}

/// Simulate a payment arriving at this receive index. The host applies the
/// effects immediately so the payer never sees a replacement address.
#[must_use]
pub fn mark_paid(app: &mut App, index: u32) -> Vec<AppEffect> {
    payment(app, index, Issuance::mark_paid)
}

/// Simulate confirmation, including a payment first seen in a block.
#[must_use]
pub fn confirm_payment(app: &mut App, index: u32) -> Vec<AppEffect> {
    payment(app, index, Issuance::confirm)
}

fn payment(app: &mut App, index: u32, update: fn(&mut Issuance, u32) -> bool) -> Vec<AppEffect> {
    app.update_root(|root, _| {
        if let Some(workspace) = child::<Workspace>(root) {
            if update(&mut workspace.receive.book, index) {
                workspace.payment_changed(index);
            }
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Transactions,
    Send,
    Receive,
    Addresses,
    Coins,
    Signers,
    Settings,
}

const SECTIONS: [Page; 7] = [
    Page::Transactions,
    Page::Send,
    Page::Receive,
    Page::Addresses,
    Page::Coins,
    Page::Signers,
    Page::Settings,
];

impl Page {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Transactions => "Transactions",
            Self::Send => "Send",
            Self::Receive => "Receive",
            Self::Addresses => "Addresses",
            Self::Coins => "Coins",
            Self::Signers => "Signers",
            Self::Settings => "Settings",
        }
    }
}

fn window(mut w: WalletSnapshot) -> (crate::shell::Shell, NodeId) {
    // Match the status bar rule for a repeated slot in a snapshot.
    w.signers.sort_by_key(|signer| signer.slot);
    w.signers.dedup_by_key(|signer| signer.slot);
    let names = crate::shell::Names::new(&w);
    let (content, rail) = content(w, &names);
    (crate::shell::Shell::new(content, names), rail)
}
fn content(w: WalletSnapshot, names: &crate::shell::Names) -> (Row, NodeId) {
    let current = Rc::new(Cell::new(Page::Transactions));
    let missing = w.coins.iter().filter(|coin| missing(coin)).count();
    let rail = navigation(current.clone(), missing);
    let rail_id = rail.id();
    let balance = w.balance.confirmed.saturating_add(w.balance.unconfirmed);
    let header = Header::new(w.name, w.threshold)
        .with_action(names.opener())
        .network(w.network, false)
        .balance_sats(Some(balance));
    let dots = w
        .signers
        .iter()
        .map(|signer| SignerStatusDot {
            slot: signer.slot,
            name: signer.name.clone(),
            presence: signer.state.presence(),
        })
        .collect();
    let status = names.status(
        StatusBar::new(backend(w.sync))
            .signers(dots)
            .nostr_waiting(w.nostr_waiting),
    );
    let receive = Receive::new(w.issuance, w.network);
    let signers = crate::signers::Directory::new(w.signers);
    let body = Workspace::new(current, w.transactions, w.coins, receive, signers);
    let main = Column::new().push(header).push_flex(1.0, body).push(status);
    (Row::new().push(rail).push_flex(1.0, main), rail_id)
}

fn navigation(current: Rc<Cell<Page>>, missing: usize) -> SideRail {
    let mut items = Vec::new();
    let mut coins = 0;
    for section in SECTIONS {
        if section == Page::Coins {
            coins = items.len();
        }
        items.push(RailItem::new(section.title()));
    }
    // Keep Transactions legible and the first coin amount in view at double text.
    const RAIL_LIMIT: f32 = 232.0;
    let rail = SideRail::new(items)
        .max_width(RAIL_LIMIT)
        .on_select(move |_, index, _| current.set(SECTIONS[index]));
    match missing {
        0 => rail,
        1 => rail.with_badge(coins, "1 needs a label"),
        n => rail.with_badge(coins, &format!("{n} need a label")),
    }
}

fn backend(sync: SyncStatus) -> BackendStatus {
    let name = sync.backend;
    match sync.state {
        SyncState::Current => BackendStatus::Connected {
            name,
            block_height: sync.height,
        },
        SyncState::Syncing { target } => BackendStatus::Syncing {
            name,
            current_height: sync.height,
            target_height: target,
        },
        SyncState::Offline => BackendStatus::Offline { name },
    }
}

pub(crate) fn settings(rail: &mut SideRail) {
    if let Some(i) = SECTIONS.iter().position(|p| *p == Page::Settings) {
        rail.set_current(i);
    }
}
