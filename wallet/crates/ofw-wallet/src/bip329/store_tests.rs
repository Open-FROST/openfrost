//! These tests check the store's record cap and that its byte count equals its JSON Lines export.

use bitcoin::hashes::Hash;
use bitcoin::{OutPoint, Txid};

use super::LabelStore;
use crate::bip329::{
    record_bytes, record_to_value, serializations_during, Bip329Record, Bip329Type,
    MAX_BIP329_RECORDS, MAX_STORE_BYTES,
};
use crate::{WalletError, WalletNetwork};

const PADDED_LABEL_BYTES: usize = 60_000;
const NET: WalletNetwork = WalletNetwork::Main;
const SPENDABLE_FLAG_BYTES: usize = r#","spendable":false"#.len();

/// Most serializations one imported record may cost: its old and its new byte count.
const SERIALIZATIONS_PER_RECORD: usize = 2;

fn outpoint() -> OutPoint {
    OutPoint::new(Txid::from_byte_array([7; 32]), 1)
}

fn output_record(account: u32, label: &str) -> Bip329Record {
    Bip329Record {
        record_type: Bip329Type::Output,
        reference: outpoint().to_string(),
        label: (!label.is_empty()).then(|| label.to_owned()),
        origin: Some(format!("tr([{account:08x}/86'/0'/0'])")),
        spendable: None,
    }
}

fn exported_bytes(store: &LabelStore) -> usize {
    store
        .records()
        .map(|rec| record_to_value(rec).to_string().len() + 1)
        .sum()
}

#[test]
fn byte_count_matches_the_escaped_export_after_import_and_freeze_sync() {
    let mut store = LabelStore::new(NET);
    let op = outpoint();
    let escaped = "\\\\".repeat(40);
    let jsonl = format!(
        "{{\"type\":\"output\",\"ref\":\"{op}\",\"origin\":\"tr([00000001/86'/0'/0'])\",\"label\":\"{escaped}\"}}\n\
         {{\"type\":\"output\",\"ref\":\"{op}\",\"origin\":\"tr([00000002/86'/0'/0'])\",\"label\":\"q\\\"q\"}}\n\
         {{\"type\":\"output\",\"ref\":\"{op}\",\"spendable\":false}}"
    );
    store.import_jsonl(&jsonl).unwrap();
    assert_eq!(store.total_bytes, exported_bytes(&store));
    store.set_output_spendable(op, true).unwrap();
    assert_eq!(store.total_bytes, exported_bytes(&store));
}

/// Fills the store until fewer bytes remain than one freeze flag needs.
fn store_without_room_for_a_flag() -> LabelStore {
    let mut store = LabelStore::new(NET);
    let big = "a".repeat(PADDED_LABEL_BYTES);
    let mut account = 0;
    while store.total_bytes + record_bytes(&output_record(account, &big)) <= MAX_STORE_BYTES {
        store
            .merge_records(vec![output_record(account, &big)])
            .unwrap();
        account += 1;
    }
    let room = MAX_STORE_BYTES - store.total_bytes;
    let pad = room + 1 - record_bytes(&output_record(account, "a")) - SPENDABLE_FLAG_BYTES / 2;
    store
        .merge_records(vec![output_record(account, &"a".repeat(pad))])
        .unwrap();
    assert!(MAX_STORE_BYTES - store.total_bytes < SPENDABLE_FLAG_BYTES);
    store
}

#[test]
fn freeze_sync_past_the_byte_cap_fails_and_changes_nothing() {
    let mut store = store_without_room_for_a_flag();
    let before = (store.clone(), store.total_bytes);
    let res = store.set_output_spendable(outpoint(), false);
    assert_eq!(res, Err(WalletError::LabelTooLarge));
    assert_eq!((store.clone(), store.total_bytes), before);
}

fn fill_to_record_cap() -> LabelStore {
    let records = (0..MAX_BIP329_RECORDS).map(|i| {
        let mut bytes = [0u8; 32];
        bytes[..8].copy_from_slice(&(i as u64).to_le_bytes());
        Bip329Record {
            record_type: Bip329Type::Tx,
            reference: Txid::from_byte_array(bytes).to_string(),
            label: Some("x".into()),
            origin: None,
            spendable: None,
        }
    });
    let mut store = LabelStore::new(NET);
    store.merge_records(records.collect()).unwrap();
    store
}

#[test]
fn cumulative_record_cap_blocks_excess_sets_and_imports() {
    let mut store = fill_to_record_cap();
    assert_eq!(store.len(), MAX_BIP329_RECORDS);
    let extra = Txid::from_byte_array([0xff; 32]);
    let set = store.set_label(Bip329Type::Tx, &extra.to_string(), None, "over");
    assert_eq!(set, Err(WalletError::InvalidLabelRecord));
    let freeze = store.set_output_spendable(OutPoint::new(extra, 0), false);
    assert_eq!(freeze, Err(WalletError::InvalidLabelRecord));
    let line = format!(r#"{{"type":"tx","ref":"{extra}","label":"over"}}"#);
    assert_eq!(
        store.import_jsonl(&line),
        Err(WalletError::InvalidLabelRecord)
    );
    assert_eq!(store.len(), MAX_BIP329_RECORDS);
}

/// Returns one JSON line per account for one outpoint, with alternating freeze flags.
fn same_outpoint_lines(count: usize) -> Vec<String> {
    let op = outpoint();
    (0..count)
        .map(|account| {
            let flag = account % 2 == 1;
            format!(
                r#"{{"type":"output","ref":"{op}","origin":"tr([{account:08x}])","spendable":{flag}}}"#
            )
        })
        .collect()
}

#[test]
fn an_import_at_the_byte_cap_does_linear_work() {
    let line_bytes = same_outpoint_lines(1)[0].len() + 1;
    let count = (MAX_STORE_BYTES / line_bytes).min(MAX_BIP329_RECORDS);
    let jsonl = same_outpoint_lines(count).join("\n");
    let mut store = LabelStore::new(NET);
    let work = serializations_during(|| assert_eq!(store.import_jsonl(&jsonl), Ok(count)));
    let bound = SERIALIZATIONS_PER_RECORD * count;
    assert!(work <= bound, "{count} records cost {work} serializations");
    let last_flag = (count - 1) % 2 == 1;
    assert!(store.records().all(|rec| rec.spendable == Some(last_flag)));
    assert_eq!(store.is_output_frozen(outpoint()), !last_flag);
    assert_eq!(store.total_bytes, exported_bytes(&store));
}

#[test]
fn a_label_edit_in_a_populated_store_costs_only_its_own_record() {
    let op = outpoint();
    let frozen = |account: u32| {
        format!(
            r#"{{"type":"output","ref":"{op}","origin":"tr([{account:08x}])","spendable":false}}"#
        )
    };
    let mut store = LabelStore::new(NET);
    store
        .import_jsonl(&[frozen(1), frozen(2)].join("\n"))
        .unwrap();
    let edit =
        format!(r#"{{"type":"output","ref":"{op}","origin":"tr([00000001])","label":"Cold"}}"#);
    let work = serializations_during(|| assert_eq!(store.import_jsonl(&edit), Ok(1)));
    assert_eq!(
        work, SERIALIZATIONS_PER_RECORD,
        "one edit cost {work} serializations"
    );
    assert_eq!(store.total_bytes, exported_bytes(&store));
}

#[test]
fn an_imported_blank_label_keeps_the_byte_count_exact() {
    let origin = "wpkh([11111111/84'/0'/0'])";
    let line = |origin: &str, label: &str| {
        format!(
            r#"{{"type":"output","ref":"{}","origin":"{origin}","label":"{label}","spendable":false}}"#,
            outpoint()
        )
    };
    let mut store = LabelStore::new(NET);
    store.import_jsonl(&line(origin, "Cold")).unwrap();
    store.import_jsonl(&line(origin, " ")).unwrap();
    assert_eq!(store.total_bytes, exported_bytes(&store));
    assert!(store.records().all(|rec| rec.label.is_none()));
}

/// Returns the reference of the `index`th record of [`fill_to_record_cap`].
fn capped_ref(index: u64) -> String {
    let mut bytes = [0u8; 32];
    bytes[..8].copy_from_slice(&index.to_le_bytes());
    Txid::from_byte_array(bytes).to_string()
}

/// Returns a reference that no record of [`fill_to_record_cap`] uses.
fn fresh_ref(index: u64) -> String {
    format!("ff{index:062x}")
}

fn tx_line(reference: &str, origin: Option<&str>, label: &str) -> String {
    let origin = origin.map_or(String::new(), |o| format!(r#","origin":"{o}""#));
    format!(r#"{{"type":"tx","ref":"{reference}"{origin},"label":"{label}"}}"#)
}

#[test]
fn a_full_store_accepts_an_import_whose_result_fits() {
    let mut store = fill_to_record_cap();
    let mut lines: Vec<String> = (0..10)
        .map(|i| tx_line(&capped_ref(i), None, " "))
        .collect();
    lines.extend((0..10).map(|i| tx_line(&fresh_ref(i), None, "new")));
    assert_eq!(store.import_jsonl(&lines.join("\n")), Ok(20));
    assert_eq!(store.len(), MAX_BIP329_RECORDS);
    let clear = tx_line(&capped_ref(10), Some("tr([11111111])"), " ");
    assert_eq!(store.import_jsonl(&clear), Ok(1));
    assert_eq!(store.len(), MAX_BIP329_RECORDS - 1);
    assert_eq!(store.total_bytes, exported_bytes(&store));
}

#[test]
fn an_import_whose_result_passes_the_record_cap_changes_nothing() {
    let mut store = fill_to_record_cap();
    let before = (store.clone(), store.total_bytes);
    let lines = [
        tx_line(&capped_ref(0), None, " "),
        tx_line(&fresh_ref(1), None, "new"),
        tx_line(&fresh_ref(2), None, "new"),
    ];
    let import = store.import_jsonl(&lines.join("\n"));
    assert_eq!(import, Err(WalletError::InvalidLabelRecord));
    assert_eq!((store.clone(), store.total_bytes), before);
}

#[test]
fn a_full_store_reimports_its_export_with_a_repeated_line() {
    let mut store = fill_to_record_cap();
    let export = store.export_jsonl();
    let first = export.lines().next().unwrap().to_owned();
    assert_eq!(
        store.import_jsonl(&format!("{export}\n{first}")),
        Ok(MAX_BIP329_RECORDS + 1)
    );
    assert_eq!(store.len(), MAX_BIP329_RECORDS);
}

#[test]
fn a_blank_line_for_an_absent_key_fits_a_full_store() {
    let mut store = fill_to_record_cap();
    let op = outpoint().to_string();
    let frozen = format!(r#"{{"type":"output","ref":"{op}","label":"Shared","spendable":false}}"#);
    let swap = format!("{}\n{frozen}", tx_line(&capped_ref(0), None, " "));
    assert_eq!(store.import_jsonl(&swap), Ok(2));
    assert_eq!(store.len(), MAX_BIP329_RECORDS);
    let mut by_set = store.clone();
    by_set
        .set_label(Bip329Type::Output, &op, Some("tr([22222222])"), " ")
        .unwrap();
    let blank =
        format!(r#"{{"type":"output","ref":"{op}","origin":"tr([22222222])","label":" "}}"#);
    assert_eq!(store.import_jsonl(&blank), Ok(1));
    assert_eq!(store, by_set);
    assert_eq!(store.len(), MAX_BIP329_RECORDS);
    assert_eq!(store.total_bytes, exported_bytes(&store));
}

#[test]
fn a_split_import_can_fail_where_the_whole_import_fits() {
    let lines = [
        tx_line(&fresh_ref(0), None, "new"),
        tx_line(&capped_ref(0), None, " "),
    ];
    let mut whole = fill_to_record_cap();
    let mut split = whole.clone();
    assert_eq!(whole.import_jsonl(&lines.join("\n")), Ok(2));
    assert_eq!(whole.len(), MAX_BIP329_RECORDS);
    let first = split.import_jsonl(&lines[0]);
    assert_eq!(first, Err(WalletError::InvalidLabelRecord));
}
