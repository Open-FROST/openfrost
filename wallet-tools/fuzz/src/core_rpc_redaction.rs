//! These checks keep wallet labels and descriptors out of debug output.

use ofw_core_rpc::{CoreUtxo, ListedDescriptor, SinceBlock, WalletTxEntry};

const LABEL_CANARY: &str = "ofw-redacted-label-canary";
const DESC_CANARY: &str = "ofw-redacted-desc-canary";

/// A wallet entry must hide its label even when the address contains the same text.
pub fn assert_tx_entry_redacted(entry: &WalletTxEntry) {
    let mut mutated = entry.clone();
    mutated.label = Some(LABEL_CANARY.to_owned());
    assert_eq!(format!("{entry:?}"), format!("{mutated:?}"));
    mutated.address = None;
    let formatted = format!("{mutated:?}");
    assert!(!formatted.contains(LABEL_CANARY));
    assert!(!formatted.contains("label:"));
}

/// Both transaction lists must hide their labels.
pub fn assert_since_block_redacted(since: &SinceBlock) {
    let mut mutated = since.clone();
    for entry in mutated.transactions.iter_mut().chain(&mut mutated.removed) {
        entry.label = Some(LABEL_CANARY.to_owned());
    }
    assert_eq!(format!("{since:?}"), format!("{mutated:?}"));
    for entry in mutated.transactions.iter_mut().chain(&mut mutated.removed) {
        entry.address = None;
    }
    let formatted = format!("{mutated:?}");
    assert!(!formatted.contains(LABEL_CANARY));
    assert!(!formatted.contains("label:"));
}

/// A listed descriptor must hide its descriptor text.
pub fn assert_descriptor_redacted(item: &ListedDescriptor) {
    let mut mutated = item.clone();
    mutated.desc = DESC_CANARY.to_owned();
    assert_eq!(format!("{item:?}"), format!("{mutated:?}"));
    let formatted = format!("{mutated:?}");
    assert!(!formatted.contains(DESC_CANARY));
    assert!(!formatted.contains("desc:"));
}

/// A wallet output must hide its descriptor even when the address contains the same text.
pub fn assert_utxo_redacted(utxo: &CoreUtxo) {
    let mut mutated = utxo.clone();
    mutated.desc = Some(DESC_CANARY.to_owned());
    assert_eq!(format!("{utxo:?}"), format!("{mutated:?}"));
    mutated.address = None;
    let formatted = format!("{mutated:?}");
    assert!(!formatted.contains(DESC_CANARY));
    assert!(!formatted.contains("desc:"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use ofw_core_rpc::{BlockHash, TxCategory, Txid};

    const TXID: Txid = Txid::from_internal_bytes([1; 32]);
    const AMOUNT_SATS: u64 = 10_000_000;

    fn payment(address: &str) -> WalletTxEntry {
        WalletTxEntry {
            txid: TXID,
            category: TxCategory::Receive,
            address: Some(address.into()),
            amount_sats: AMOUNT_SATS as i64,
            fee_sats: None,
            vout: Some(0),
            confirmations: 0,
            block_hash: None,
            block_height: None,
            time: 1,
            label: Some("Payroll Alice".into()),
            replaced_by_txid: None,
            wallet_conflicts: Vec::new(),
            mempool_conflicts: Vec::new(),
            trusted: None,
            abandoned: Some(false),
        }
    }

    #[test]
    fn address_can_contain_the_label_field_name() {
        for address in ["label:", LABEL_CANARY] {
            assert_tx_entry_redacted(&payment(address));
        }
    }

    #[test]
    fn both_lists_can_have_addresses_that_look_like_labels() {
        let since = SinceBlock {
            transactions: vec![payment("label:")],
            removed: vec![payment(LABEL_CANARY)],
            last_block: BlockHash::from_internal_bytes([2; 32]),
        };
        assert_since_block_redacted(&since);
    }

    #[test]
    fn listed_descriptor_hides_the_descriptor_text() {
        let item = ListedDescriptor {
            desc: "addr(tb1pexample)#33333333".into(),
            timestamp: 1,
            active: false,
            internal: None,
            range: None,
            next_index: None,
        };
        assert_descriptor_redacted(&item);
    }

    #[test]
    fn address_can_contain_the_descriptor_field_name() {
        let mut utxo = CoreUtxo {
            txid: TXID,
            vout: 0,
            address: Some("desc:".into()),
            script_pubkey: vec![0x51, 0x20, 0x00],
            amount_sats: AMOUNT_SATS,
            confirmations: 1,
            spendable: true,
            solvable: true,
            safe: true,
            desc: Some("tr(example)#1234abcd".into()),
        };
        assert_utxo_redacted(&utxo);
        utxo.address = Some(DESC_CANARY.into());
        assert_utxo_redacted(&utxo);
    }
}
