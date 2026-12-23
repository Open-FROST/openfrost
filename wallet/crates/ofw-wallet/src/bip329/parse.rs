//! This module parses and validates BIP-329 JSON label objects across all six record types.

use std::borrow::Cow;
use std::str::FromStr;

use bitcoin::bip32::Xpub;
use bitcoin::secp256k1::{PublicKey, XOnlyPublicKey};
use bitcoin::{Address, OutPoint, Txid};
use ofw_codec::hex;
use ofw_json::{Limits, Value};

use crate::bip329::origin::normalize_origin;
use crate::bip329::{Bip329Record, Bip329Type, MAX_LABEL_BYTES, MAX_ORIGIN_BYTES};
use crate::{WalletError, WalletNetwork};

/// Maximum JSON byte length accepted for a single BIP-329 JSONL line (512 KiB).
const MAX_LINE_BYTES: usize = 512 * 1024;

/// Most JSON values in one line. Each value after the first needs a byte and a separator, so the
/// byte cap binds first. A long BIP-329 `heights` history of an address therefore still parses.
const MAX_LINE_VALUES: usize = MAX_LINE_BYTES / 2;

/// JSON limits of one line.
const LINE_LIMITS: Limits = Limits {
    max_bytes: MAX_LINE_BYTES,
    max_values: MAX_LINE_VALUES,
    max_depth: 4,
};

/// Longest Bitcoin address string: BIP-173 caps a Bech32 string at 90 characters.
const MAX_ADDRESS_LEN: usize = 90;

/// Hex lengths of x-only, compressed, and uncompressed public keys.
const PUBKEY_HEX_LENS: [usize; 3] = [64, 66, 130];

/// Parses every record of a known type in `jsonl`, in order.
///
/// Every line gets its secret scan, so a secret in any line wins over every other error. After
/// the first other error, the remaining lines only get their scan. The store checks its caps on
/// the merged result, so this parser counts no records.
pub(super) fn parse_jsonl(
    jsonl: &str,
    expected_net: WalletNetwork,
) -> Result<Vec<Bip329Record>, WalletError> {
    let mut records = Vec::new();
    let mut outcome = Ok(());
    for line in jsonl.lines().filter(|line| !line.trim().is_empty()) {
        let value = decode_screened_line(line)?;
        if outcome.is_ok() {
            outcome = value
                .ok_or(WalletError::InvalidLabelRecord)
                .and_then(|value| parse_record_value(&value, expected_net))
                .map(|record| records.extend(record));
        }
    }
    outcome.map(|()| records)
}

/// Decodes one BIP-329 JSON line and scans each of its object keys and strings for secrets.
///
/// The scan also covers skipped record types and unknown members. A line that doesn't decode gets
/// one scan of its raw text and then gives `Ok(None)`.
fn decode_screened_line(line: &str) -> Result<Option<Value>, WalletError> {
    match ofw_json::parse(line.as_bytes(), LINE_LIMITS) {
        Ok(value) => {
            crate::screen::refuse_json_secrets(&value)?;
            Ok(Some(value))
        }
        Err(_) => crate::screen::refuse_secret(line).map(|()| None),
    }
}

/// Parses one already-decoded BIP-329 JSON object, returning `Ok(None)` for unknown string types.
///
/// The caller has already scanned `value` for secrets.
pub(crate) fn parse_record_value(
    value: &Value,
    expected_net: WalletNetwork,
) -> Result<Option<Bip329Record>, WalletError> {
    if !matches!(value, Value::Object(_)) {
        return Err(WalletError::InvalidLabelRecord);
    }
    let Some(record_type) = parse_known_type(req_str(value, "type")?) else {
        return Ok(None);
    };
    let reference = validate_reference(record_type, req_str(value, "ref")?, expected_net)?;
    let label = opt_str(value, "label")?.map(normalize_label).transpose()?;
    let origin = opt_str(value, "origin")?.map(parse_origin).transpose()?;
    let spendable = opt_bool(value, "spendable")?;
    if spendable.is_some() && record_type != Bip329Type::Output {
        return Err(WalletError::InvalidLabelRecord);
    }
    Ok(Some(Bip329Record {
        record_type,
        reference,
        label: label.map(Cow::into_owned),
        origin,
        spendable,
    }))
}

/// Serializes one [`Bip329Record`] into a deterministic `ofw_json::Value`.
pub(crate) fn record_to_value(record: &Bip329Record) -> Value {
    let mut fields = vec![
        (
            "type".into(),
            Value::String(record.record_type.as_str().into()),
        ),
        ("ref".into(), Value::String(record.reference.clone())),
    ];
    if let Some(label) = &record.label {
        fields.push(("label".into(), Value::String(label.clone())));
    }
    if let Some(origin) = &record.origin {
        fields.push(("origin".into(), Value::String(origin.clone())));
    }
    if let Some(spendable) = record.spendable {
        fields.push(("spendable".into(), Value::Bool(spendable)));
    }
    Value::Object(fields)
}

/// Checks a label and returns it with each run of line breaks and tabs folded to one space.
///
/// The caller has already scanned the label for secrets. The 64 KiB cap applies before the fold
/// copies the label. Every other hidden control character fails.
pub(crate) fn normalize_label(text: &str) -> Result<Cow<'_, str>, WalletError> {
    if text.len() > MAX_LABEL_BYTES {
        return Err(WalletError::LabelTooLarge);
    }
    let folded = crate::text::fold_line_breaks(text);
    if crate::text::has_hidden_controls(&folded) {
        return Err(WalletError::InvalidLabelRecord);
    }
    Ok(folded)
}

/// Checks an origin's size cap, then returns its canonical BIP-329 spelling.
pub(super) fn parse_origin(text: &str) -> Result<String, WalletError> {
    if text.len() > MAX_ORIGIN_BYTES {
        return Err(WalletError::InvalidLabelRecord);
    }
    normalize_origin(text)
}

/// Validates and normalizes the `ref` field for each of the six BIP-329 record types.
pub(super) fn validate_reference(
    record_type: Bip329Type,
    raw: &str,
    expected_net: WalletNetwork,
) -> Result<String, WalletError> {
    match record_type {
        Bip329Type::Tx => parse_txid_ref(raw),
        Bip329Type::Addr => parse_addr_ref(raw, expected_net),
        Bip329Type::Pubkey => parse_pubkey_ref(raw),
        Bip329Type::Input | Bip329Type::Output => parse_outpoint_ref(raw),
        Bip329Type::Xpub => parse_xpub_ref(raw, expected_net),
    }
}

fn parse_known_type(text: &str) -> Option<Bip329Type> {
    match text {
        "tx" => Some(Bip329Type::Tx),
        "addr" => Some(Bip329Type::Addr),
        "pubkey" => Some(Bip329Type::Pubkey),
        "input" => Some(Bip329Type::Input),
        "output" => Some(Bip329Type::Output),
        "xpub" => Some(Bip329Type::Xpub),
        _ => None,
    }
}

fn parse_txid_ref(raw: &str) -> Result<String, WalletError> {
    if raw.len() != 64 {
        return Err(WalletError::InvalidLabelRecord);
    }
    let txid = Txid::from_str(raw).map_err(|_| WalletError::InvalidLabelRecord)?;
    Ok(txid.to_string())
}

/// Labels can refer to any valid address on this network without granting permission to pay.
fn parse_addr_ref(raw: &str, expected_net: WalletNetwork) -> Result<String, WalletError> {
    if raw.len() > MAX_ADDRESS_LEN {
        return Err(WalletError::InvalidLabelRecord);
    }
    let unchecked = Address::from_str(raw).map_err(|_| WalletError::InvalidLabelRecord)?;
    let btc_net = expected_net.to_bitcoin_network();
    if !unchecked.is_valid_for_network(btc_net) {
        return Err(WalletError::WrongNetwork);
    }
    let checked = unchecked
        .require_network(btc_net)
        .map_err(|_| WalletError::InvalidLabelRecord)?;
    Ok(checked.to_string())
}

fn parse_pubkey_ref(raw: &str) -> Result<String, WalletError> {
    if !PUBKEY_HEX_LENS.contains(&raw.len()) {
        return Err(WalletError::InvalidLabelRecord);
    }
    let bytes = hex::decode(raw).map_err(|_| WalletError::InvalidLabelRecord)?;
    match bytes.len() {
        32 => {
            let pk =
                XOnlyPublicKey::from_slice(&bytes).map_err(|_| WalletError::InvalidLabelRecord)?;
            Ok(pk.to_string())
        }
        33 | 65 => {
            let _ = PublicKey::from_slice(&bytes).map_err(|_| WalletError::InvalidLabelRecord)?;
            Ok(hex::encode(&bytes))
        }
        _ => Err(WalletError::InvalidLabelRecord),
    }
}

fn parse_outpoint_ref(raw: &str) -> Result<String, WalletError> {
    let (txid_str, vout_str) = raw.split_once(':').ok_or(WalletError::InvalidLabelRecord)?;
    if txid_str.len() != 64 || vout_str.is_empty() || !vout_str.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(WalletError::InvalidLabelRecord);
    }
    let txid = Txid::from_str(txid_str).map_err(|_| WalletError::InvalidLabelRecord)?;
    let vout: u32 = vout_str
        .parse()
        .map_err(|_| WalletError::InvalidLabelRecord)?;
    Ok(OutPoint { txid, vout }.to_string())
}

fn parse_xpub_ref(raw: &str, expected_net: WalletNetwork) -> Result<String, WalletError> {
    if raw.len() > 120 {
        return Err(WalletError::InvalidLabelRecord);
    }
    let xpub = Xpub::from_str(raw).map_err(|_| WalletError::InvalidLabelRecord)?;
    if !crate::descriptor::has_master_key_fields(&xpub) {
        return Err(WalletError::InvalidLabelRecord);
    }
    if xpub.network != expected_net.to_network_kind() {
        return Err(WalletError::WrongNetwork);
    }
    Ok(xpub.to_string())
}

fn req_str<'a>(value: &'a Value, key: &str) -> Result<&'a str, WalletError> {
    match value.get(key) {
        Some(Value::String(s)) => Ok(s.as_str()),
        _ => Err(WalletError::InvalidLabelRecord),
    }
}

fn opt_str<'a>(value: &'a Value, key: &str) -> Result<Option<&'a str>, WalletError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(WalletError::InvalidLabelRecord),
    }
}

fn opt_bool(value: &Value, key: &str) -> Result<Option<bool>, WalletError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(WalletError::InvalidLabelRecord),
    }
}
