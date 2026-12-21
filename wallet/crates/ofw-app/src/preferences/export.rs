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
pub(crate) fn labels(
    network: WalletNetwork,
    txs: &[Transaction],
    coins: &[Coin],
    book: &Issuance,
) -> Result<String, WalletError> {
    let mut store = LabelStore::new(network);
    for tx in txs {
        if let Some(label) = &tx.label {
            store.set_label(Bip329Type::Tx, &tx.txid, None, label)?;
        }
    }
    for addr in book.addresses() {
        if let Some(label) = &addr.label {
            store.set_label(Bip329Type::Addr, addr.address, None, label)?;
        }
    }
    for coin in coins {
        if let Some(label) = &coin.label {
            store.set_label(Bip329Type::Output, &coin.outpoint, None, label)?;
        }
        let outpoint = coin
            .outpoint
            .parse()
            .map_err(|_| WalletError::InvalidLabelRecord)?;
        store.set_output_spendable(outpoint, !coin.frozen)?;
    }
    Ok(store.export_jsonl())
}
