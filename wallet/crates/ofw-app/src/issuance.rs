//! In-memory payment requests for the signet demo.
//!
//! The two append-only lists are the record. Retiring a request changes its
//! state in place. Neither labels nor the set of unspent coins allocate indexes.

use std::sync::OnceLock;

use crate::Coin;

/// Longest label accepted by the demo's request form, in Unicode scalars.
pub const MAX_REQUEST_LABEL: usize = 80;
const CHANGE_SLOTS: usize = 4;
const MORE_CHANGE: usize = 124;
mod spend;

/// The two chains have independent index spaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Chain {
    /// Addresses for payment requests.
    Receive,
    /// Outputs returning change to the wallet.
    Change,
}

/// A payment request owns exactly one receive index for its entire lifetime.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct RequestId {
    index: u32,
    serial: u64,
}

impl RequestId {
    // Clones retain existing ids, but two writers on divergent copies must
    // never allocate the same identity. This demo lives in one process.
    fn fresh(index: u32) -> Result<Self, IssueError> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let serial = NEXT
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| IssueError::Exhausted)?;
        Ok(Self { index, serial })
    }
}

/// Each index can move only toward retirement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AddressState {
    /// Held or burned by a send draft. Never open for a payment request.
    Reserved,
    /// Attached to an unpaid request.
    Open,
    /// Paid once, even if the payment later disappears.
    Used,
    /// The wallet observed multiple payments.
    Reused,
    /// Conflicting request owners permanently prevent payment presentation.
    Disputed,
}

/// One record in the demo issuance history.
#[derive(Clone, PartialEq, Eq)]
pub struct Address {
    /// Receive or change.
    pub chain: Chain,
    /// Zero-based position on that chain.
    pub index: u32,
    /// Fixed signet fixture text.
    pub address: &'static str,
    /// Current use of the address.
    pub state: AddressState,
    /// Why the address was reused, if known.
    pub reuse: Option<crate::Reuse>,
    /// Request identity, absent for change and unsolicited receipts.
    pub request_id: Option<RequestId>,
    /// Private wallet label, if known.
    pub label: Option<String>,
    /// A payment has been confirmed.
    pub confirmed: bool,
    pub(crate) owner: Option<RequestId>,
    pub(crate) outpoint: Option<String>,
}

/// Reasons a new demo request cannot be created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueError {
    /// A private key cannot label a request.
    PrivateKeyRefused,
    /// A short, visible label is required.
    Label,
    /// No fresh fixture address remains.
    Exhausted,
}

/// The last record on each chain is its highest issued index. There are no
/// holes and no operation removes a record or returns it to the open state.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Issuance {
    receive: Vec<Address>,
    change: Vec<Address>,
    retired: std::collections::BTreeSet<String>,
    pub(crate) last_demo: Option<u64>,
    pub(crate) paid: std::collections::BTreeSet<Vec<u8>>,
}

const CHANGE_BIT: u64 = 1 << u32::BITS;
impl Address {
    pub(crate) fn key(&self) -> u64 {
        let chain = if self.chain == Chain::Change {
            CHANGE_BIT
        } else {
            0
        };
        chain | u64::from(self.index)
    }
}

impl Issuance {
    pub(crate) fn by_key(&self, key: u64) -> Option<&Address> {
        let chain = if key & CHANGE_BIT == 0 {
            Chain::Receive
        } else {
            Chain::Change
        };
        self.get(chain, u32::try_from(key & !CHANGE_BIT).ok()?)
    }
    /// All issued addresses, receive first and then change.
    pub fn addresses(&self) -> impl Iterator<Item = &Address> {
        self.receive.iter().chain(&self.change)
    }

    /// Last issued index on this chain, including paid addresses.
    pub fn highest_issued(&self, chain: Chain) -> Option<u32> {
        self.rows(chain).last().map(|a| a.index)
    }

    /// Look up an issued record, including a retired one.
    pub fn get(&self, chain: Chain, index: u32) -> Option<&Address> {
        self.rows(chain).get(index as usize)
    }

    fn rows(&self, chain: Chain) -> &[Address] {
        match chain {
            Chain::Receive => &self.receive,
            Chain::Change => &self.change,
        }
    }

    /// Reserve the next receive index before returning its new request.
    pub fn open(&mut self, label: &str) -> Result<&Address, IssueError> {
        check_label(label)?;
        self.skip_paid(Chain::Receive)?;
        self.append(
            Chain::Receive,
            Some(label.to_owned()),
            AddressState::Open,
            None,
            false,
        )
    }

    pub(crate) fn recent_labels(&self) -> impl Iterator<Item = (u32, &str)> {
        self.receive
            .iter()
            .rev()
            .filter_map(|a| Some((a.index + 1, a.label.as_deref()?)))
            .filter(|(_, label)| check_label(label).is_ok())
    }

    /// Open requests in reverse issuance order.
    pub fn open_requests(&self) -> impl Iterator<Item = &Address> {
        self.receive
            .iter()
            .rev()
            .filter(|a| a.state == AddressState::Open)
    }

    /// Only the original request can expose an unpaid address for payment.
    pub fn reopen(&self, id: RequestId) -> Option<&Address> {
        self.get(Chain::Receive, id.index)
            .filter(|a| a.request_id == Some(id) && a.state == AddressState::Open)
    }

    /// The payment link carries only the open request's address.
    pub fn payment_uri(&self, id: RequestId) -> Option<String> {
        self.reopen(id)
            .map(|row| format!("bitcoin:{}", row.address))
    }

    /// Retire an issued receive index immediately. Repeated notifications
    /// of the same payment, including replacements, have no further effect.
    pub fn mark_paid(&mut self, index: u32) -> bool {
        let Some(row) = self.receive.get_mut(index as usize) else {
            return false;
        };
        if !matches!(row.state, AddressState::Open | AddressState::Reserved) {
            return false;
        }
        row.state = AddressState::Used;
        true
    }

    /// Record confirmation, including when the first sighting is in a block.
    pub fn confirm(&mut self, index: u32) -> bool {
        self.mark_paid(index);
        let Some(row) = self.receive.get_mut(index as usize) else {
            return false;
        };
        !std::mem::replace(&mut row.confirmed, true)
    }

    fn append(
        &mut self,
        chain: Chain,
        label: Option<String>,
        state: AddressState,
        reuse: Option<crate::Reuse>,
        confirmed: bool,
    ) -> Result<&Address, IssueError> {
        let rows = self.rows_mut(chain);
        let index = u32::try_from(rows.len()).map_err(|_| IssueError::Exhausted)?;
        let address = fixture_text(chain, rows.len()).ok_or(IssueError::Exhausted)?;
        let reserved = state == AddressState::Reserved;
        // A labelled chain observation does not create a payment request.
        let requested = state == AddressState::Open;
        rows.push(Address {
            chain,
            index,
            address,
            state,
            reuse,
            confirmed,
            label,
            owner: reserved.then(|| RequestId::fresh(index)).transpose()?,
            outpoint: None,
            request_id: requested.then(|| RequestId::fresh(index)).transpose()?,
        });
        rows.last().ok_or(IssueError::Exhausted)
    }

    pub(crate) fn seed(&mut self, chain: Chain, coin: &Coin) -> Result<(), IssueError> {
        let state = if coin.reuse.is_some() {
            AddressState::Reused
        } else {
            AddressState::Used
        };
        self.append(
            chain,
            coin.label.clone(),
            state,
            coin.reuse,
            coin.confirmations > 0,
        )?;
        if let Some(row) = self.rows_mut(chain).last_mut() {
            row.outpoint = Some(coin.outpoint.clone());
        }
        Ok(())
    }
}

mod merge;

pub(crate) fn valid_label(text: &str) -> bool {
    text.chars().nth(MAX_REQUEST_LABEL).is_none() && has_label(text)
}

pub(crate) fn check_label(text: &str) -> Result<(), IssueError> {
    crate::check_input(text).map_err(|e| match e {
        crate::InputError::TooLong => IssueError::Label,
        crate::InputError::PrivateKey => IssueError::PrivateKeyRefused,
    })?;
    valid_label(text).then_some(()).ok_or(IssueError::Label)
}

// Folding runs of line breaks and tabs to a space, as BIP-329 does,
// cannot add a visible scalar. Preserve the original for escaped display.
pub(crate) fn has_label(text: &str) -> bool {
    text.chars().any(ofw_ui::is_label_content)
}

// These synthetic witness programs have no signing keys. The first four
// and last addresses belong exclusively to change. Keep existing fixture indexes stable.
pub(crate) fn fixture_text(chain: Chain, index: usize) -> Option<&'static str> {
    static TEXT: OnceLock<Vec<&str>> = OnceLock::new();
    let all = TEXT.get_or_init(|| {
        include_str!("signet.txt")
            .split_ascii_whitespace()
            .collect()
    });
    let split = all.len().checked_sub(MORE_CHANGE)?;
    match chain {
        Chain::Receive => all.get(CHANGE_SLOTS..split)?.get(index),
        Chain::Change if index < CHANGE_SLOTS => all.get(index),
        Chain::Change => all.get(split..)?.get(index - CHANGE_SLOTS),
    }
    .copied()
}

#[cfg(test)]
#[path = "issuance_tests.rs"]
mod tests;
