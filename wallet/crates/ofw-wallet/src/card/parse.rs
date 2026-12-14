//! This module parses version-1 public wallet card JSON documents.

use std::collections::BTreeSet;

use ofw_codec::hex;
use ofw_json::{Limits, Value};

use crate::bip329::parse_record_value;
use crate::card::{
    validate_name, CardSigner, WalletCard, MAX_CARD_BYTES, MAX_CARD_SIGNERS, WALLET_CARD_VERSION,
};
use crate::{LabelStore, WalletDescriptor, WalletError, WalletNetwork};

/// Strict JSON parser limits applied to public wallet cards.
const CARD_JSON_LIMITS: Limits = Limits {
    max_bytes: MAX_CARD_BYTES,
    max_values: 262_144,
    max_depth: 16,
};

pub(super) fn parse_card_json(
    json_text: &str,
    expected_net: WalletNetwork,
) -> Result<WalletCard, WalletError> {
    let value = decode_screened_card(json_text)?;
    let (version, network) = parse_card_header(&value, expected_net)?;
    let name = validate_name(req_str(&value, "name")?)?;
    let descriptor = WalletDescriptor::parse(req_str(&value, "descriptor")?, expected_net)?;
    let birthday_height = req_u64(&value, "birthday_height")?;
    let threshold = parse_threshold(&value)?;
    let signers = parse_signers(&value)?;
    let labels = parse_card_labels(&value, expected_net)?;
    let card = WalletCard {
        version,
        name,
        network,
        threshold,
        descriptor,
        birthday_height,
        signers,
        labels,
    };
    card.validate()?;
    Ok(card)
}

/// Decodes a card and scans the card for secrets before any other check.
///
/// The size cap comes first, because the cap bounds the scan. A card that doesn't decode gets one
/// scan of its raw text, like a BIP-329 line.
fn decode_screened_card(json_text: &str) -> Result<Value, WalletError> {
    if json_text.len() > MAX_CARD_BYTES {
        return Err(WalletError::InvalidWalletCard);
    }
    match ofw_json::parse(json_text.as_bytes(), CARD_JSON_LIMITS) {
        Ok(value) => refuse_card_secrets(&value).map(|()| value),
        Err(_) => crate::screen::refuse_secret(json_text).and(Err(WalletError::InvalidWalletCard)),
    }
}

/// Scans every key and string of the card before any other check.
///
/// The top-level descriptor skips only its well-formed trailing checksum, as in
/// [`WalletDescriptor::parse`], because a checksum such as `xprvqqqq` looks like a key prefix.
fn refuse_card_secrets(value: &Value) -> Result<(), WalletError> {
    let Value::Object(members) = value else {
        return crate::screen::refuse_json_secrets(value);
    };
    members.iter().try_for_each(|(key, item)| {
        crate::screen::refuse_secret(key)?;
        match (key.as_str(), item) {
            ("descriptor", Value::String(text)) => {
                crate::descriptor::refuse_descriptor_secret(text)
            }
            _ => crate::screen::refuse_json_secrets(item),
        }
    })
}

fn parse_card_header(
    value: &Value,
    expected_net: WalletNetwork,
) -> Result<(u64, WalletNetwork), WalletError> {
    let version = req_u64(value, "version")?;
    if version != WALLET_CARD_VERSION {
        return Err(WalletError::InvalidWalletCard);
    }
    let network = WalletNetwork::parse_name(req_str(value, "network")?)?;
    if network != expected_net {
        return Err(WalletError::WrongNetwork);
    }
    Ok((version, network))
}

fn parse_threshold(value: &Value) -> Result<Option<(u16, u16)>, WalletError> {
    let Some(entry) = value.get("threshold") else {
        return Ok(None);
    };
    if matches!(entry, Value::Null) {
        return Ok(None);
    }
    let t = u16::try_from(req_u64(entry, "t")?).map_err(|_| WalletError::InvalidWalletCard)?;
    let n = u16::try_from(req_u64(entry, "n")?).map_err(|_| WalletError::InvalidWalletCard)?;
    if t == 0 || t > n || usize::from(n) > MAX_CARD_SIGNERS {
        return Err(WalletError::InvalidWalletCard);
    }
    Ok(Some((t, n)))
}

fn parse_signers(value: &Value) -> Result<Vec<CardSigner>, WalletError> {
    let Some(Value::Array(items)) = value.get("signers") else {
        return Err(WalletError::InvalidWalletCard);
    };
    if items.len() > MAX_CARD_SIGNERS {
        return Err(WalletError::InvalidWalletCard);
    }
    let mut seen_slots = BTreeSet::new();
    let mut signers = Vec::with_capacity(items.len());
    for item in items {
        let slot =
            u16::try_from(req_u64(item, "slot")?).map_err(|_| WalletError::InvalidWalletCard)?;
        if !seen_slots.insert(slot) {
            return Err(WalletError::InvalidWalletCard);
        }
        signers.push(CardSigner {
            slot,
            name: validate_name(req_str(item, "name")?)?,
            kind: validate_name(req_str(item, "kind")?)?,
            manufacturer: validate_name(req_str(item, "manufacturer")?)?,
            id: validate_name(req_str(item, "id")?)?,
            fingerprint: parse_opt_fingerprint(item)?,
        });
    }
    Ok(signers)
}

fn parse_card_labels(
    value: &Value,
    expected_net: WalletNetwork,
) -> Result<Option<LabelStore>, WalletError> {
    let items = match value.get("labels") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Array(items)) => items,
        Some(_) => return Err(WalletError::InvalidWalletCard),
    };
    let mut records = Vec::with_capacity(items.len());
    for item in items {
        // Unknown string types are skipped, as in JSON Lines import, for BIP-329 forward
        // compatibility.
        if let Some(record) = parse_record_value(item, expected_net)? {
            records.push(record);
        }
    }
    let mut store = LabelStore::new(expected_net);
    store.merge_records(records)?;
    Ok(Some(store))
}

fn parse_opt_fingerprint(item: &Value) -> Result<Option<[u8; 4]>, WalletError> {
    match item.get("fingerprint") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.len() == 8 => {
            let bytes = hex::decode(text).map_err(|_| WalletError::InvalidWalletCard)?;
            let arr: [u8; 4] = bytes
                .try_into()
                .map_err(|_| WalletError::InvalidWalletCard)?;
            Ok(Some(arr))
        }
        Some(_) => Err(WalletError::InvalidWalletCard),
    }
}

fn req_str<'a>(value: &'a Value, key: &str) -> Result<&'a str, WalletError> {
    match value.get(key) {
        Some(Value::String(s)) => Ok(s.as_str()),
        _ => Err(WalletError::InvalidWalletCard),
    }
}

fn req_u64(value: &Value, key: &str) -> Result<u64, WalletError> {
    match value.get(key) {
        Some(Value::Number(num)) => num.as_u64().ok_or(WalletError::InvalidWalletCard),
        _ => Err(WalletError::InvalidWalletCard),
    }
}

#[cfg(test)]
#[path = "parse_tests.rs"]
mod tests;
