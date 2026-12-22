use super::Info;
use crate::{Coin, Issuance, Signer, Transaction};
use ofw_wallet::{
    Bip329Type, CardSigner, LabelStore, WalletCard, WalletDescriptor, WalletError, WalletNetwork,
    WALLET_CARD_VERSION,
};

// Public BIP-86 example account encoded for test networks. The synthetic
// payment addresses in the demo are independent examples.
const ACCOUNT: &str = "tpubDC3pD7UZXnsgh3EBjbtBQiB1FnLask7UHBSunZ1DPK4dCFFZoFRkgxHB8gt42FvLzx1DpxfHWxAsYaY6b643RVcGjDxXxns7wKKYnnfEcbB";

impl Info {
    pub fn descriptor(&self) -> Result<WalletDescriptor, WalletError> {
        if self.net() != WalletNetwork::Signet {
            return Err(WalletError::WrongNetwork);
        }
        WalletDescriptor::parse(&format!("tr({ACCOUNT}/<0;1>/*)"), self.net())
    }
    pub fn card(&self, signers: &[Signer]) -> Result<String, WalletError> {
        WalletCard {
            version: WALLET_CARD_VERSION,
            name: self.name.clone(),
            network: self.net(),
            threshold: (self.threshold != (0, 0)).then_some(self.threshold),
            descriptor: self.descriptor()?,
            birthday_height: self.settings.birthday,
            signers: signers.iter().map(public_signer).collect(),
            labels: None,
        }
        .to_json()
    }
}
fn public_signer(s: &Signer) -> CardSigner {
    CardSigner {
        slot: s.slot,
        name: s.name.clone(),
        kind: s.kind.label().into(),
        manufacturer: s.manufacturer.clone(),
        id: format!("demo-{}", s.device_id),
        fingerprint: None,
    }
}
pub(crate) struct Labels {
    pub json: String,
    pub skipped: Vec<String>,
}

pub(crate) fn labels(
    network: WalletNetwork,
    txs: &[Transaction],
    coins: &[Coin],
    book: &Issuance,
) -> Result<Labels, WalletError> {
    let mut skipped = Vec::new();
    let mut store = LabelStore::new(network);
    write_history(&mut store, &mut skipped, txs, book);
    write_coins(&mut store, &mut skipped, coins)?;
    Ok(Labels {
        json: store.export_jsonl(),
        skipped,
    })
}
fn write_history(
    store: &mut LabelStore,
    skipped: &mut Vec<String>,
    txs: &[Transaction],
    book: &Issuance,
) {
    for (i, tx) in txs.iter().enumerate() {
        if let Some(label) = &tx.label {
            if store
                .set_label(Bip329Type::Tx, &tx.txid, None, label)
                .is_err()
            {
                skipped.push(format!("Transaction {}", i + 1));
            }
        }
    }
    for addr in book.addresses() {
        if let Some(label) = &addr.label {
            if store
                .set_label(Bip329Type::Addr, addr.address, None, label)
                .is_err()
            {
                skipped.push(format!("{:?} {}", addr.chain, addr.index));
            }
        }
    }
}
fn write_coins(
    store: &mut LabelStore,
    skipped: &mut Vec<String>,
    coins: &[Coin],
) -> Result<(), WalletError> {
    for (i, coin) in coins.iter().enumerate() {
        if let Some(label) = &coin.label {
            if store
                .set_label(Bip329Type::Output, &coin.outpoint, None, label)
                .is_err()
            {
                skipped.push(format!("Coin {}", i + 1));
            }
        }
        let outpoint = coin
            .outpoint
            .parse()
            .map_err(|_| WalletError::InvalidLabelRecord)?;
        store.set_output_spendable(outpoint, !coin.frozen)?;
    }
    Ok(())
}
