mod build;
mod change;
mod export;
mod finalize;
mod import;
mod metadata;
mod mixed;
mod outside;
mod recheck;
mod reservations;
mod reuse;
mod snapshot;

use bitcoin::absolute::LockTime;
use bitcoin::{Script, ScriptBuf};
use ofw_select::{manual, Coin, FeeRate, OutPoint, Recipient, Selection};
use ofw_wallet::{attach_descriptor_checksum, KeychainKind, WalletDescriptor, WalletNetwork};

use crate::WalletCoin;

pub(crate) const XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";

fn descriptor(body: &str) -> WalletDescriptor {
    let text = attach_descriptor_checksum(body).unwrap();
    WalletDescriptor::parse(&text, WalletNetwork::Main).unwrap()
}

fn wallet() -> WalletDescriptor {
    descriptor(&format!("tr([73c5da0a/86'/0'/0']{XPUB}/9/<3;7>/*)"))
}

fn coins() -> [WalletCoin; 2] {
    [KeychainKind::External, KeychainKind::Internal].map(|keychain| {
        let index = if keychain == KeychainKind::External {
            4
        } else {
            8
        };
        let mut txid = [0; 32];
        txid[0] = index as u8;
        WalletCoin {
            coin: Coin {
                outpoint: OutPoint { txid, vout: index },
                value: 10_000,
                confirmed: true,
                frozen: false,
            },
            keychain,
            index,
        }
    })
}

fn payee() -> ScriptBuf {
    let mut script = vec![0, 20];
    script.extend([42; 20]);
    Script::from_bytes(&script).to_owned()
}

fn selection() -> Selection {
    let recipient = Recipient {
        script: ofw_select::Script::Witness(22),
        value: 13_000,
    };
    manual(
        &coins().map(|c| c.coin),
        &[recipient],
        FeeRate::from_sat_per_kvb(2000).unwrap(),
    )
    .unwrap()
}

fn lock() -> LockTime {
    LockTime::from_consensus(789_000)
}

pub(crate) fn proposal() -> bitcoin::Psbt {
    crate::build(
        &wallet(),
        &selection(),
        &coins(),
        &[payee()],
        Some(12),
        lock(),
    )
    .unwrap()
}

fn ready(result: crate::Extraction) -> crate::Finalized {
    let crate::Extraction::Ready(done) = result else {
        panic!("wallet-only transaction should be ready");
    };
    done
}

struct Fixture {
    wallet: ofw_wallet::DerivationState,
    history: crate::AddressHistory,
    change: Option<crate::ChangeReservation>,
}

fn fixture(descriptor: &WalletDescriptor, index: Option<u32>) -> Fixture {
    const GAP: u32 = 4;
    let mut wallet = ofw_wallet::DerivationState::new(descriptor.clone(), GAP).unwrap();
    if descriptor.has_internal() {
        for entry in coins() {
            wallet.mark_used(entry.keychain, entry.index).unwrap();
        }
    }
    let change = index.map(|index| {
        if index > 0 {
            wallet.mark_used(KeychainKind::Internal, index - 1).unwrap();
        }
        crate::ChangeReservation::reserve(&mut wallet).unwrap()
    });
    Fixture {
        wallet,
        history: crate::AddressHistory {
            reserved_change: index,
            ..Default::default()
        },
        change,
    }
}

fn review_receive(p: &bitcoin::Psbt) -> crate::Result<crate::Reviewed> {
    let mut data = fixture(&wallet(), Some(12));
    data.reserve_receive();
    data.reader(&coins()).parse(&p.serialize())
}

impl Fixture {
    fn reserve_receive(&mut self) -> ScriptBuf {
        let (index, _, script) = self.wallet.reveal_next(KeychainKind::External).unwrap();
        self.history.reserved_receives.insert(index);
        script
    }

    fn reader<'a>(&'a self, coins: &'a [WalletCoin]) -> crate::Import<'a> {
        crate::Import {
            wallet: &self.wallet,
            coins,
            lock_time: lock(),
            history: &self.history,
            change: self.change.as_ref(),
        }
    }
}
