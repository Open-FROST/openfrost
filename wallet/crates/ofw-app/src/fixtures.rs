//! Deterministic snapshots for the demo and headless tests. All identifiers are synthetic.

use ofw_ui::MAX_BTC_SATS;

use crate::{
    Balance, Coin, NetworkKind, Signer, SignerPresence, SignerTransport, SyncState, SyncStatus,
    Transaction, WalletSnapshot,
};

const TIP: u64 = 275_041;
const STRESS_ROWS: usize = 1_001;
const LONG_LABEL_RUN: usize = 12_000;
const NOVEMBER: &str = "2026-11";
const FROZEN: &str = "Emergency reserve";

/// A new wallet during its first scan.
pub fn empty() -> WalletSnapshot {
    WalletSnapshot {
        name: "New wallet".into(),
        threshold: (2, 3),
        network: NetworkKind::Signet,
        balance: Balance::default(),
        sync: SyncStatus {
            backend: "Bitcoin Core".into(),
            height: 0,
            state: SyncState::Syncing { target: TIP },
        },
        signers: signers(),
        nostr_waiting: 0,
        issuance: crate::Issuance::default(),
        transactions: Vec::new(),
        coins: Vec::new(),
    }
}

fn signers() -> Vec<Signer> {
    use SignerPresence::{Here, Offline, Waiting};
    use SignerTransport::{Nostr, Qr, Usb};
    [
        ("Desk", Usb, Here),
        ("Vault", Qr, Offline),
        ("Phone", Nostr, Waiting),
    ]
    .into_iter()
    .map(|(name, kind, state)| Signer {
        name: name.into(),
        kind,
        state,
    })
    .collect()
}

/// A signet wallet with a pending receipt, a frozen coin, a missing label and a reused address.
pub fn normal() -> WalletSnapshot {
    // Repeated loads describe one issuance history, including its request ids.
    static SNAPSHOT: std::sync::OnceLock<WalletSnapshot> = std::sync::OnceLock::new();
    SNAPSHOT.get_or_init(build_normal).clone()
}

fn build_normal() -> WalletSnapshot {
    let mut wallet = empty();
    wallet.name = "North Shore".into();
    wallet.nostr_waiting = 1;
    wallet.sync.height = TIP;
    wallet.sync.state = SyncState::Current;
    wallet.transactions = history();
    wallet.coins = outputs();
    seed_addresses(&mut wallet, "Project deposit");
    for coin in &wallet.coins {
        if coin.confirmations == 0 {
            wallet.balance.unconfirmed += coin.amount;
        } else {
            wallet.balance.confirmed += coin.amount;
        }
    }
    wallet
}

fn history() -> Vec<Transaction> {
    vec![
        tx(30, 0, 2_150_000, Some("November invoice")),
        tx(29, 132, -28_000, Some("Hosting")),
        tx(28, 271, 4_000_000, Some("Client deposit")),
        tx(24, 866, 6_500_000, Some("Quarterly transfer")),
        tx(23, 996, 1_200_000, None),
        tx(21, 1_288, 838_000, Some("Workshop receipts")),
        tx(19, 1_570, -180_000, Some("Office supplies")),
        tx(17, 1_848, 3_380_000, Some("October invoice")),
        tx(14, 2_296, -450_000, Some("Studio rent")),
        tx(12, 2_581, 5_950_000, Some("Project milestone")),
        tx(8, 3_135, -3_000_000, Some("Equipment")),
        tx(3, 3_871, 15_500_000, Some("Opening transfer")),
    ]
}

fn tx(day: usize, confirmations: u32, net: i64, label: Option<&str>) -> Transaction {
    Transaction {
        txid: format!("{day:064x}"),
        time: format!("{NOVEMBER}-{day:02}T12:00:00Z"),
        confirmations,
        net,
        fee: 420,
        label: label.map(str::to_owned),
    }
}

fn outputs() -> Vec<Coin> {
    let mut reused = coin(29, 132, 810_000, Some("Workshop fund"));
    reused.reuse = Some(crate::Reuse::RepeatPayments);
    vec![
        coin(30, 0, 2_150_000, Some("November invoice")),
        coin(28, 271, 4_000_000, Some("Client deposit")),
        coin(24, 866, 6_500_000, Some(FROZEN)),
        coin(23, 996, 1_200_000, None),
        reused,
        coin(19, 1_570, 3_200_000, Some("Office change")),
        coin(14, 2_296, 5_500_000, Some("Rent change")),
        coin(8, 3_135, 12_500_000, Some("Equipment change")),
    ]
}

fn coin(id: usize, confirmations: u32, amount: u64, label: Option<&str>) -> Coin {
    Coin {
        outpoint: format!("{id:064x}:0"),
        amount,
        label: label.map(str::to_owned),
        confirmations,
        reuse: None,
        frozen: label == Some(FROZEN),
    }
}

/// Stress both tables with long, deceptive labels, the supply limit and many rows.
pub fn hostile() -> WalletSnapshot {
    // Repeated loads describe one issuance history, including its request ids.
    static SNAPSHOT: std::sync::OnceLock<WalletSnapshot> = std::sync::OnceLock::new();
    SNAPSHOT.get_or_init(build_hostile).clone()
}

fn build_hostile() -> WalletSnapshot {
    let long = format!(
        "Office\u{202e}99\n\u{2066}[vault]\u{200b} {}",
        "a".repeat(LONG_LABEL_RUN)
    );
    let mut wallet = empty();
    wallet.name.clone_from(&long);
    wallet.sync.backend = "Relay\u{202e}\n[offline]".into();
    wallet.sync.state = SyncState::Offline;
    wallet.signers[0].name.clone_from(&long);
    wallet.balance.confirmed = MAX_BTC_SATS;
    for i in 0..STRESS_ROWS {
        let label = match i {
            0 => Some(long.as_str()),
            1 => None,
            _ => Some("Invoice\u{202e}123\u{202c}\t[paid]"),
        };
        let sign = if i % 2 == 0 { 1 } else { -1 };
        let mut row = tx(1, u32::MAX, sign * MAX_BTC_SATS as i64, label);
        row.txid = format!("{i:064x}");
        wallet.transactions.push(row);
        let amount = if i == 0 { MAX_BTC_SATS } else { 0 };
        wallet.coins.push(coin(i, u32::MAX, amount, label));
    }
    seed_addresses(&mut wallet, "Workshop\u{202e}99\n[deposit]");
    wallet
}

fn seed_addresses(wallet: &mut WalletSnapshot, recent: &str) {
    const CHANGE_OUTPUTS: usize = 3;
    let change_start = wallet.coins.len().saturating_sub(CHANGE_OUTPUTS);
    for (i, coin) in wallet.coins.iter().enumerate() {
        let chain = if i < change_start {
            crate::Chain::Receive
        } else {
            crate::Chain::Change
        };
        let _ = wallet.issuance.seed(chain, coin);
    }
    for label in ["Studio rent", recent] {
        let _ = wallet.issuance.open(label);
    }
}
