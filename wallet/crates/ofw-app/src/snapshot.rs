use crate::{NetworkKind, SignerPresence, SignerTransport};

/// A read-only input to the window. Names and labels are untrusted source text.
/// Signer slots come from the wallet and survive reordering.
#[derive(Clone, PartialEq, Eq)]
pub struct WalletSnapshot {
    /// Wallet name.
    pub name: String,
    /// Required signatures and total number of signers.
    pub threshold: (u16, u16),
    /// Bitcoin network.
    pub network: NetworkKind,
    /// Unspent amounts.
    pub balance: Balance,
    /// Demo preferences. These contain no credentials.
    pub settings: crate::Settings,
    /// Last backend update.
    pub sync: SyncStatus,
    /// Pending Nostr requests, independent of signer presence.
    pub nostr_waiting: usize,
    /// One signer per slot, in any order.
    pub signers: Vec<Signer>,
    /// Issued addresses and payment history, independent of unspent outputs.
    pub issuance: crate::Issuance,
    /// History in initial display order.
    pub transactions: Vec<Transaction>,
    /// Unspent outputs in initial display order.
    pub coins: Vec<Coin>,
}

/// Both amounts are in satoshis.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Balance {
    /// Value in confirmed outputs.
    pub confirmed: u64,
    /// Value in outputs awaiting confirmation.
    pub unconfirmed: u64,
}

/// The wallet's view of the chain.
#[derive(Clone, PartialEq, Eq)]
pub struct SyncStatus {
    /// Backend name.
    pub backend: String,
    /// Last scanned block.
    pub height: u64,
    /// Progress or connection state.
    pub state: SyncState,
}

/// Progress toward the backend tip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncState {
    /// Scanning up to the given height.
    Syncing {
        /// Last known chain tip.
        target: u64,
    },
    /// Caught up.
    Current,
    /// Disconnected.
    Offline,
}

/// The current evidence about a signer's manufacturer.
#[derive(Clone, PartialEq, Eq)]
pub enum SignerBadge {
    /// A manufacturer check passed for the stated scope and date.
    Checked {
        /// What the check covered.
        what: String,
        /// When the check passed.
        when: String,
    },
    /// No manufacturer check passed. A phone check cannot confer this badge.
    NotChecked {
        /// An optional, separate observation about the phone.
        phone_check: Option<String>,
    },
}

/// A signer's current operational state, independent of verification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignerState {
    /// No active connection.
    Offline,
    /// Waiting for a local response.
    Waiting,
    /// Available to the wallet.
    Ready,
    /// A request has gone to a remote signer.
    AskedOverNostr,
}

impl SignerState {
    /// The same three presence indicators appear on the status bar.
    pub const fn presence(self) -> SignerPresence {
        match self {
            Self::Offline => SignerPresence::Offline,
            Self::Ready => SignerPresence::Here,
            Self::Waiting | Self::AskedOverNostr => SignerPresence::Waiting,
        }
    }
}

/// Backup evidence for the current snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupStatus {
    /// The signer did not include a report.
    NoReport,
    /// The signer has yet to confirm a backup.
    Unconfirmed,
    /// The signer reported confirmation.
    Confirmed,
    /// A previously confirmed backup now reads as unconfirmed.
    PossibleRollback,
}
impl BackupStatus {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::NoReport => "No backup report",
            Self::Unconfirmed => "Backup not confirmed",
            Self::Confirmed => "Backup confirmed",
            Self::PossibleRollback => "Possible backup rollback",
        }
    }
}

/// One participant in the demo. All text comes from untrusted input.
#[derive(Clone, PartialEq, Eq)]
pub struct Signer {
    /// Stable demo device identity across renames and slot changes.
    pub device_id: u64,
    /// Stable, one-based wallet slot, independent of display order.
    pub slot: u16,
    /// User-supplied name. Retain malformed input for inspection.
    pub name: String,
    /// Manufacturer as reported by the device.
    pub manufacturer: String,
    /// Model as reported by the device.
    pub model: String,
    /// Current check of the manufacturer.
    pub badge: SignerBadge,
    /// How this signer connects.
    pub kind: SignerTransport,
    /// Current availability.
    pub state: SignerState,
    /// Date of the last health check, if known.
    pub last_health_check: Option<String>,
    /// Most recent backup evidence.
    pub backup: BackupStatus,
}

impl Signer {
    /// Protocol names contain 1 to 14 printable ASCII bytes without outer spaces.
    pub fn has_valid_name(&self) -> bool {
        const MAX_NAME_BYTES: usize = 14;
        (1..=MAX_NAME_BYTES).contains(&self.name.len())
            && self.name.trim() == self.name
            && self.name.bytes().all(|b| b == b' ' || b.is_ascii_graphic())
    }
}

/// One change to the wallet balance.
#[derive(Clone, PartialEq, Eq)]
pub struct Transaction {
    /// Full transaction identifier, independent of list order.
    pub txid: String,
    /// UTC time in fixed-width ISO 8601 form.
    pub time: String,
    /// Zero until mined.
    pub confirmations: u32,
    /// Signed balance change in satoshis, including any fee paid.
    pub net: i64,
    /// Transaction fee in satoshis.
    pub fee: u64,
    /// Optional transaction label.
    pub label: Option<String>,
}

/// One unspent output.
#[derive(Clone, PartialEq, Eq)]
pub struct Coin {
    /// Transaction identifier and output index.
    pub outpoint: String,
    /// Output value in satoshis.
    pub amount: u64,
    /// Optional label on the receiving address.
    pub label: Option<String>,
    /// Zero until mined.
    pub confirmations: u32,
    /// Reason this address was reused, including payments since spent.
    pub reuse: Option<Reuse>,
    /// Whether to exclude this coin from spending.
    pub frozen: bool,
}

/// How the wallet detected address reuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reuse {
    /// More than one independent payment reached this address.
    RepeatPayments,
    /// Several outputs in one transaction pay the same address.
    MultipleOutputs,
}

impl Reuse {
    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::RepeatPayments => "This address received more than one payment.",
            Self::MultipleOutputs => "One transaction sent several outputs to this address.",
        }
    }
}

impl Balance {
    pub(crate) fn reconciled(&self, coins: &[Coin]) -> Option<u64> {
        let mut seen = std::collections::BTreeSet::new();
        for coin in coins {
            if !seen.insert(crate::send::point(&coin.outpoint).ok()?) {
                return None;
            }
        }
        let subtotal = |confirmed| {
            ofw_ui::checked_sum_sats(
                coins
                    .iter()
                    .filter(|coin| (coin.confirmations > 0) == confirmed)
                    .map(|coin| coin.amount),
            )
        };
        if subtotal(true)? != self.confirmed || subtotal(false)? != self.unconfirmed {
            return None;
        }
        ofw_ui::checked_sum_sats([self.confirmed, self.unconfirmed])
    }
}
