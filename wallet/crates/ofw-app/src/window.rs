use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::{
    App, AppEffect, BackendStatus, Column, Header, NodeId, RailItem, Row, SideRail, Size,
    StatusBar, Theme, Widget,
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
pub fn wallet(mut snapshot: WalletSnapshot) -> App {
    prepare(&mut snapshot);
    let (root, rail) = window(snapshot, None);
    let mut app = App::new(Box::new(root), Theme::light())
        .with_title(TITLE)
        .with_single_press_buttons()
        .with_input_screen(crate::screen);
    app.resize(WINDOW_SIZE, 1.0);
    let _ = app.set_focus(Some(rail));
    app
}

/// Refresh this demo wallet. The window retains its issued indexes and
/// retirements. Signers keeps focus by slot. Send keeps the current signet
/// form and rechecks any review. Settings keeps the active section and
/// unchanged fields. Other pages return to
/// Transactions. Selection and local freezes reset. Use a separate window
/// for a different wallet. Apply the returned effects.
#[must_use]
pub fn replace_snapshot(app: &mut App, mut snapshot: WalletSnapshot) -> Vec<AppEffect> {
    prepare(&mut snapshot);
    if let Some(previous) = workspace(app.root()) {
        snapshot.issuance.retain_history(&previous.receive.book);
        if let Some(page @ (Page::Signers | Page::Settings)) = previous.current {
            return refresh_page(app, snapshot, page);
        }
        if previous.current == Some(Page::Send)
            && previous.receive.signet
            && snapshot.network == crate::NetworkKind::Signet
        {
            return refresh_page(app, snapshot, Page::Send);
        }
    }
    let prior = (app.root() as &dyn std::any::Any).downcast_ref::<crate::shell::Shell>();
    let (mut root, rail) = window(snapshot, prior.map(|shell| &shell.names));
    let mut effects = app.update_root(|old, _| {
        if let (Some(next), Some(prev)) = (child::<Workspace>(&mut root), child::<Workspace>(old)) {
            next.carry_drafts(prev);
        }
    });
    effects.extend(app.set_root(Box::new(root)));
    effects.extend(app.set_focus(Some(rail)).1);
    effects
}

fn refresh_page(app: &mut App, snapshot: WalletSnapshot, page: Page) -> Vec<AppEffect> {
    let focus = app.focus();
    let mut fallback = None;
    let mut effects = app.update_root(|root, _| {
        if let Some(shell) = child::<crate::shell::Shell>(root) {
            fallback = match page {
                Page::Send => shell.refresh_send(snapshot, focus),
                Page::Settings => shell.refresh_settings(snapshot, focus),
                _ => shell.refresh_signers(snapshot, focus),
            };
        }
    });
    if let Some(id) = fallback {
        effects.extend(app.set_focus(Some(id)).1);
    }
    restore_focus(app, &mut effects, focus);
    effects
}

fn workspace(root: &dyn Widget) -> Option<&Workspace> {
    (root as &dyn std::any::Any)
        .downcast_ref::<Workspace>()
        .or_else(|| root.children().into_iter().find_map(workspace))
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
    let prior = app.focus();
    let mut effects = app.update_root(|root, _| {
        if let Some(workspace) = child::<Workspace>(root) {
            if update(&mut workspace.receive.book, index) {
                workspace.payment_changed(index);
                if workspace.expired_send() {
                    if let Some(shell) = child::<crate::shell::Shell>(root) {
                        shell.close_send_reader();
                    }
                }
            }
        }
    });
    restore_focus(app, &mut effects, prior);
    effects
}
// A modal can queue focus for an opener that the new review removed.
fn restore_focus(app: &mut App, effects: &mut Vec<AppEffect>, prior: Option<NodeId>) {
    if prior.is_some() && app.focus().is_none() {
        if let Some(target) =
            workspace(app.root()).and_then(|w| crate::workspace::stops(w).first().copied())
        {
            effects.extend(app.set_focus(Some(target)).1);
        }
    }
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

fn prepare(w: &mut WalletSnapshot) {
    let host = &mut w.settings.backend.host;
    if crate::screen(host).is_err() {
        ofw_ui::wipe_string(host);
    }
    // Match the status bar rule for a repeated slot in a snapshot.
    w.signers.sort_by_key(|signer| signer.slot);
    w.signers.dedup_by_key(|signer| signer.slot);
}

fn window(
    mut w: WalletSnapshot,
    prior: Option<&crate::shell::Names>,
) -> (crate::shell::Shell, NodeId) {
    let names = crate::shell::Names::new(&w, prior);
    let rail = NodeId::next();
    let signers = crate::signers::Directory::new(std::mem::take(&mut w.signers));
    let row = content(w, &names, signers, rail, Page::Transactions);
    (crate::shell::Shell::new(row, names), rail)
}

pub(crate) fn content(
    w: WalletSnapshot,
    names: &crate::shell::Names,
    signers: crate::signers::Directory,
    rail_id: NodeId,
    page: Page,
) -> Row {
    let info = crate::preferences::Info::new(&w);
    let current = Rc::new(Cell::new(page));
    let missing = w.coins.iter().filter(|coin| missing(coin)).count();
    let rail = navigation(current.clone(), missing).with_id(rail_id);
    let balance = ofw_ui::checked_sum_sats([w.balance.confirmed, w.balance.unconfirmed]);
    let header = Header::new(w.name, w.threshold)
        .with_action(names.opener())
        .network(w.network, false)
        .balance_sats(Some(display_balance(balance)));
    let status = status_bar(names, w.sync, &signers, w.nostr_waiting);
    let receive = Receive::new(w.issuance, w.network);
    let body = Workspace::new(
        current,
        w.transactions,
        w.coins,
        receive,
        signers,
        info,
        balance,
    );
    let main = Column::new().push(header).push_flex(1.0, body).push(status);
    Row::new().push(rail).push_flex(1.0, main)
}
// Header reserves None for an unknown balance. Keep its invalid marker out of arithmetic.
pub(crate) fn display_balance(balance: Option<u64>) -> u64 {
    const INVALID: u64 = ofw_ui::MAX_BTC_SATS + 1;
    balance.unwrap_or(INVALID)
}
fn status_bar(
    names: &crate::shell::Names,
    sync: SyncStatus,
    signers: &crate::signers::Directory,
    waiting: usize,
) -> StatusBar {
    names.status(
        StatusBar::new(backend(sync))
            .signers(signers.dots())
            .nostr_waiting(waiting),
    )
}
fn navigation(current: Rc<Cell<Page>>, missing: usize) -> SideRail {
    let items = SECTIONS
        .iter()
        .map(|section| RailItem::new(section.title()))
        .collect();
    // Keep Transactions legible and the first coin amount in view at double text.
    const RAIL_LIMIT: f32 = 232.0;
    let start = SECTIONS
        .iter()
        .position(|p| *p == current.get())
        .unwrap_or_default();
    let rail = SideRail::new(items)
        .current(start)
        .max_width(RAIL_LIMIT)
        .on_select(move |_, index, _| current.set(SECTIONS[index]));
    let mut rail = rail;
    update_badge(&mut rail, missing);
    rail
}
pub(crate) fn update_badge(rail: &mut SideRail, missing: usize) {
    let Some(index) = SECTIONS.iter().position(|p| *p == Page::Coins) else {
        return;
    };
    let reason = match missing {
        0 => None,
        1 => Some("1 needs a label".into()),
        n => Some(format!("{n} need a label")),
    };
    rail.set_badge(index, reason.as_deref());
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

#[cfg(test)]
#[path = "window/settings_test.rs"]
mod settings_test;

#[cfg(test)]
mod send_test;
