use crate::{NetworkKind, SignerPresence, SignerTransport};

/// A read-only input to the window. Names and labels are untrusted source text.
/// Signer order gives the slot numbers, starting at one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WalletSnapshot {
    /// Wallet name.
    pub name: String,
    /// Required signatures and total number of signers.
    pub threshold: (u16, u16),
    /// Bitcoin network.
    pub network: NetworkKind,
    /// Unspent amounts.
    pub balance: Balance,
    /// Last backend update.
    pub sync: SyncStatus,
    /// Pending Nostr requests, independent of signer presence.
    pub nostr_waiting: usize,
    /// Signers in slot order.
    pub signers: Vec<Signer>,
    /// Issued addresses and payment history, independent of unspent outputs.
    pub issuance: crate::Issuance,
    /// History in initial display order.
    pub transactions: Vec<Transaction>,
    /// Unspent outputs in initial display order.
    pub coins: Vec<Coin>,
}

/// Both amounts are in satoshis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Balance {
    /// Value in confirmed outputs.
    pub confirmed: u64,
    /// Value in outputs awaiting confirmation.
    pub unconfirmed: u64,
}

/// The wallet's view of the chain.
#[derive(Clone, Debug, PartialEq, Eq)]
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

/// One participant and its present availability.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signer {
    /// Signer nickname.
    pub name: String,
    /// How this signer connects.
    pub kind: SignerTransport,
    /// Current availability.
    pub state: SignerPresence,
}

/// One change to the wallet balance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transaction {
    /// Abbreviated identifier for display only.
    pub short_txid: String,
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
#[derive(Clone, Debug, PartialEq, Eq)]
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
