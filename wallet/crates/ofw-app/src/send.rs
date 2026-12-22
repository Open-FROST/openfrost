//! Unsigned signet drafts for the in-memory demo. There are no keys or network calls.
mod fund;
mod plan;
use crate::{Chain, Coin, Issuance, RequestId};
use ofw_wallet::{Bip21Uri, WalletNetwork};
pub use plan::Plan;
use std::collections::BTreeSet;

/// One editable recipient. A BIP-21 amount must agree with any typed amount.
#[derive(Default)]
pub struct Payee {
    /// Signet address or bitcoin URI.
    pub address: String,
    /// Whole satoshis, blank for a URI amount, or max for a single recipient.
    pub amount: String,
    owner: Option<RequestId>,
    refused: Option<Refusal>,
}

enum Refusal {
    PrivateKey,
    Address,
    Amount,
}

impl Refusal {
    fn check(address: &str, amount: &str) -> Option<Self> {
        use crate::InputError::{PrivateKey, TooLong};
        match (crate::check_input(address), crate::check_input(amount)) {
            (Err(PrivateKey), _) | (_, Err(PrivateKey)) => Some(Self::PrivateKey),
            (Err(TooLong), _) => Some(Self::Address),
            (_, Err(TooLong)) => Some(Self::Amount),
            (Ok(()), Ok(())) => None,
        }
    }
}

impl Payee {
    /// Begin with no right to spend to an issued wallet address.
    pub fn new(address: &str, amount: &str) -> Self {
        let refused = Refusal::check(address, amount);
        if refused.is_some() {
            return Self {
                refused,
                ..Self::default()
            };
        }
        Self {
            refused,
            address: address.into(),
            amount: amount.into(),
            owner: None,
        }
    }

    fn target(&self, index: usize, book: &Issuance) -> Result<Bip21Uri, Problem> {
        if let Some(reason) = &self.refused {
            return Err(match reason {
                Refusal::PrivateKey => Problem::PrivateKeyRefused,
                Refusal::Address => Problem::Address(index),
                Refusal::Amount => Problem::Amount(index),
            });
        }
        let uri = parse(&self.address, index)?;
        let dest = uri.address().to_string();
        // The canonical signet encoding identifies one script. Include
        // unissued pool entries so a guessed future index cannot collide.
        if own(&dest)
            && self.owner.and_then(|id| book.held(Chain::Receive, id)) != Some(dest.as_str())
        {
            return Err(Problem::Own(index));
        }
        Ok(uri)
    }
}

pub(crate) fn own(dest: &str) -> bool {
    use std::sync::OnceLock;
    static POOL: OnceLock<BTreeSet<&str>> = OnceLock::new();
    POOL.get_or_init(|| {
        include_str!("signet.txt")
            .split_ascii_whitespace()
            .collect()
    })
    .contains(dest)
}

pub(crate) fn parse(text: &str, i: usize) -> Result<Bip21Uri, Problem> {
    const SCHEME: &str = "bitcoin:";
    if text.len() > ofw_wallet::MAX_BIP21_LEN {
        return Err(Problem::Address(i));
    }
    let bare = !text.contains(':');
    if bare && (text.len() > ofw_wallet::MAX_BIP21_LEN - SCHEME.len() || text.contains('?')) {
        return Err(Problem::Address(i));
    }
    crate::check_input(text).map_err(|error| match error {
        crate::InputError::TooLong => Problem::Address(i),
        crate::InputError::PrivateKey => Problem::PrivateKeyRefused,
    })?;
    let wrapped;
    let uri = if bare {
        wrapped = format!("{SCHEME}{text}");
        &wrapped
    } else {
        text
    };
    Bip21Uri::parse(uri, WalletNetwork::Signet).map_err(|e| match e {
        ofw_wallet::WalletError::PrivateKeyRefused => Problem::PrivateKeyRefused,
        _ => Problem::Address(i),
    })
}

/// A separate draft owns each fresh change reservation. Dropping it burns the index.
pub struct Draft {
    /// Payment destinations in output order.
    pub payees: Vec<Payee>,
    /// Whole satoshis per virtual byte.
    pub rate: String,
    /// Outpoints picked by hand, or automatic selection when absent.
    pub picks: Option<BTreeSet<String>>,
    change: Option<RequestId>,
    pub(crate) label: String,
    pub(crate) notes: std::collections::BTreeMap<String, String>,
}

impl Default for Draft {
    fn default() -> Self {
        const DEFAULT_RATE: &str = "2";
        Self {
            payees: vec![Payee::default()],
            rate: DEFAULT_RATE.into(),
            picks: None,
            change: None,
            label: String::new(),
            notes: Default::default(),
        }
    }
}

impl Draft {
    pub(crate) fn still_refused(&self, i: usize, old: &str, book: &Issuance) -> bool {
        self.payees
            .get(i)
            .is_some_and(|p| p.address == old && matches!(p.target(i, book), Err(Problem::Own(_))))
    }
    /// Replace a recipient with a new, exclusively reserved receive index.
    pub fn fresh(&mut self, index: usize, book: &mut Issuance) -> Result<(), Problem> {
        let p = self.payees.get_mut(index).ok_or(Problem::Address(index))?;
        if let Ok(uri) = parse(&p.address, index) {
            if let Some(sats) = uri.amount_sats() {
                fund::recipient(index, &uri, &p.amount)?;
                p.amount = sats.to_string();
            }
        }
        let (owner, address) = book.reserve(Chain::Receive)?;
        p.address = address.into();
        p.owner = Some(owner);
        Ok(())
    }

    /// Validate every output and reserve change only after successful selection.
    /// Supply the other open drafts in this window for the payee reuse warning.
    pub fn review(
        &mut self,
        book: &mut Issuance,
        coins: &[Coin],
        others: &[Self],
    ) -> Result<Plan, Problem> {
        let (targets, selection, reuse) = self.funding(book, coins, others)?;
        let change = if selection.change().is_some() {
            Some(self.reserve_change(book)?)
        } else {
            None
        };
        Plan::build(book, coins, targets, selection, change, reuse)
    }
    // A refresh can invalidate approval but must never issue an address.
    pub(crate) fn recheck(
        &self,
        book: &Issuance,
        coins: &[Coin],
        others: &[Self],
    ) -> Result<Plan, Problem> {
        let (targets, selection, reuse) = self.funding(book, coins, others)?;
        let change = if selection.change().is_some() {
            Some(
                self.change
                    .and_then(|id| book.held(Chain::Change, id))
                    .ok_or(Problem::Exhausted)?,
            )
        } else {
            None
        };
        Plan::build(book, coins, targets, selection, change, reuse)
    }
    // Public draft fields can change after construction. Check all of them
    // before a format or length error on an earlier field can end the review.
    fn check_inputs(&self) -> Result<(), Problem> {
        let rate = crate::check_input(&self.rate);
        if matches!(rate, Err(crate::InputError::PrivateKey)) {
            return Err(Problem::PrivateKeyRefused);
        }
        let mut length = None;
        for (i, p) in self.payees.iter().enumerate() {
            if matches!(p.refused, Some(Refusal::PrivateKey)) {
                return Err(Problem::PrivateKeyRefused);
            }
            if let Some(problem) = Refusal::check(&p.address, &p.amount) {
                length.get_or_insert(match problem {
                    Refusal::PrivateKey => return Err(Problem::PrivateKeyRefused),
                    Refusal::Amount => Problem::Amount(i),
                    Refusal::Address => Problem::Address(i),
                });
            }
        }
        if let Some(problem) = length {
            return Err(problem);
        }
        rate.map_err(|_| Problem::Select(ofw_select::Error::InvalidFeeRate))
    }

    fn funding(
        &self,
        book: &Issuance,
        coins: &[Coin],
        others: &[Self],
    ) -> Result<(Vec<Bip21Uri>, ofw_select::Selection, bool), Problem> {
        self.check_inputs()?;
        let targets = self
            .payees
            .iter()
            .enumerate()
            .map(|(i, p)| p.target(i, book))
            .collect::<Result<Vec<_>, _>>()?;
        let reuse = repeated(&targets, book, others);
        let selection = fund::select(self, coins, &targets)?;
        Ok((targets, selection, reuse))
    }

    fn reserve_change(&mut self, book: &mut Issuance) -> Result<&'static str, Problem> {
        if let Some(address) = self.change.and_then(|id| book.held(Chain::Change, id)) {
            return Ok(address);
        }
        let (id, address) = book.reserve(Chain::Change)?;
        self.change = Some(id);
        Ok(address)
    }
}

fn repeated(targets: &[Bip21Uri], book: &Issuance, others: &[Draft]) -> bool {
    let mut seen = book.paid.clone();
    for p in others.iter().flat_map(|d| &d.payees) {
        if let Ok(uri) = parse(&p.address, 0) {
            seen.insert(uri.address().script_pubkey().into_bytes());
        }
    }
    targets
        .iter()
        .any(|p| !seen.insert(p.address().script_pubkey().into_bytes()))
}

/// A recoverable draft error. Recipient indexes start at zero.
#[derive(PartialEq, Eq)]
pub enum Problem {
    /// This watch-only wallet refuses private keys.
    PrivateKeyRefused,
    /// Invalid destination or unsupported payment URI.
    Address(usize),
    /// The destination belongs to this wallet without this recipient's reservation.
    Own(usize),
    /// Invalid or conflicting payment amounts.
    Amount(usize),
    /// The selector rejected the payment.
    Select(ofw_select::Error),
    /// A picked coin disappeared or has an invalid outpoint.
    Coin,
    /// A visible transaction label is required.
    Label,
    /// The fixture pool cannot provide fresh change or a new payment address.
    Exhausted,
}

impl Draft {
    pub(crate) fn has_content(&self) -> bool {
        self.payees
            .iter()
            .any(|p| !p.address.is_empty() || !p.amount.is_empty())
            || self.change.is_some()
            || self.picks.is_some()
            || !self.label.is_empty()
            || self.rate != Self::default().rate
    }
}
