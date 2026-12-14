//! This module parses and validates BIP-329 JSON label objects across all six record types.

use std::str::FromStr;

use bitcoin::bip32::Xpub;
use bitcoin::secp256k1::{PublicKey, XOnlyPublicKey};
use bitcoin::{Address, OutPoint, Txid};
use ofw_codec::hex;
use ofw_json::{Limits, Value};

use crate::bip329::origin::normalize_origin;
use crate::bip329::{
    Bip329Record, Bip329Type, LabelStore, MAX_BIP329_RECORDS, MAX_LABEL_BYTES, MAX_ORIGIN_BYTES,
};
use crate::{WalletError, WalletNetwork};

/// Maximum JSON byte length accepted for a single BIP-329 JSONL line (512 KiB).
const MAX_LINE_BYTES: usize = 512 * 1024;

/// Longest Bitcoin address string: BIP-173 caps a Bech32 string at 90 characters.
const MAX_ADDRESS_LEN: usize = 90;

/// Parses one BIP-329 JSON line, returning `Ok(None)` for unknown string record types.
pub(super) fn parse_line_optional(
    line: &str,
    expected_net: WalletNetwork,
) -> Result<Option<Bip329Record>, WalletError> {
    let limits = Limits {
        max_bytes: MAX_LINE_BYTES,
        max_values: 64,
        max_depth: 4,
    };
    let value =
        ofw_json::parse(line.as_bytes(), limits).map_err(|_| WalletError::InvalidLabelRecord)?;
    parse_record_value(&value, expected_net)
}

/// Parses one already-decoded BIP-329 JSON object, returning `Ok(None)` for unknown string types.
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
    let label = opt_str(value, "label")?;
    label.as_deref().map(validate_label_text).transpose()?;
    let origin = opt_str(value, "origin")?;
    let origin = origin.as_deref().map(parse_origin).transpose()?;
    let spendable = opt_bool(value, "spendable")?;
    if spendable.is_some() && record_type != Bip329Type::Output {
        return Err(WalletError::InvalidLabelRecord);
    }
    Ok(Some(Bip329Record {
        record_type,
        reference,
        label,
        origin,
        spendable,
    }))
}

/// Validates every record inside `store` against `expected_net`, size caps, and secret refusal.
pub(crate) fn validate_store_for_network(
    store: &LabelStore,
    expected_net: WalletNetwork,
) -> Result<(), WalletError> {
    if store.len() > MAX_BIP329_RECORDS {
        return Err(WalletError::InvalidLabelRecord);
    }
    for rec in store.records() {
        validate_reference(rec.record_type, &rec.reference, expected_net)?;
        if let Some(text) = rec.label.as_deref() {
            validate_label_text(text)?;
        }
        if let Some(text) = rec.origin.as_deref() {
            if parse_origin(text)? != text {
                return Err(WalletError::InvalidLabelRecord);
            }
        }
        if rec.spendable.is_some() && rec.record_type != Bip329Type::Output {
            return Err(WalletError::InvalidLabelRecord);
        }
    }
    Ok(())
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

/// Checks that a label string fits the 64 KiB cap, has no NUL bytes, and holds no secret keys.
pub(crate) fn validate_label_text(text: &str) -> Result<(), WalletError> {
    if text.len() > MAX_LABEL_BYTES || text.bytes().any(|b| b == 0) {
        return Err(WalletError::LabelTooLarge);
    }
    if crate::descriptor::contains_secret_key_material(text) {
        return Err(WalletError::PrivateKeyRefused);
    }
    Ok(())
}

/// Checks an origin's size cap and secret refusal, then returns its canonical BIP-329 spelling.
pub(super) fn parse_origin(text: &str) -> Result<String, WalletError> {
    if text.len() > MAX_ORIGIN_BYTES || text.bytes().any(|b| b == 0) {
        return Err(WalletError::LabelTooLarge);
    }
    if crate::descriptor::contains_secret_key_material(text) {
        return Err(WalletError::PrivateKeyRefused);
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
    if crate::descriptor::contains_secret_key_material(raw) {
        return Err(WalletError::PrivateKeyRefused);
    }
    let xpub = Xpub::from_str(raw).map_err(|_| WalletError::InvalidLabelRecord)?;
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

fn opt_str(value: &Value, key: &str) -> Result<Option<String>, WalletError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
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
