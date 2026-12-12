//! This module validates, encodes, and parses Bitcoin Core `importdescriptors` requests and replies.

use ofw_json::{Number, Value};

use crate::error::sanitize_ascii;
use crate::parse::{req_bool, req_i64, req_str};
use crate::{CoreRpcError, ImportDescriptor, ImportResult};

/// Warning and error messages inside `importdescriptors` truncate at 160 ASCII characters.
const MAX_IMPORT_NOTE_LEN: usize = 160;

/// Maximum non-hardened BIP-32 child derivation index accepted by Bitcoin Core (`2^31 - 1`).
const MAX_DERIVATION_INDEX: u32 = (1u32 << 31) - 1;

/// Maximum inclusive descriptor range span accepted by Bitcoin Core (`1_000_000`).
const MAX_IMPORT_RANGE_SPAN: u64 = 1_000_000;

/// Default upper bound Bitcoin Core uses when `range` is omitted on a ranged descriptor.
const DEFAULT_IMPORT_RANGE_END: u32 = 1_000;

/// This validates and encodes one [`ImportDescriptor`] with `timestamp: "now"`.
pub(crate) fn encode_import_now(desc: &ImportDescriptor) -> Result<Value, CoreRpcError> {
    validate_import_descriptor(desc)?;
    let mut fields = vec![
        ("desc".into(), Value::String(desc.desc.clone())),
        ("active".into(), Value::Bool(desc.active)),
        ("timestamp".into(), Value::String("now".into())),
    ];
    push_optional_import_fields(&mut fields, desc);
    Ok(Value::Object(fields))
}

/// This runs pre-flight checks matching Bitcoin Core's `importdescriptors` constraints.
fn validate_import_descriptor(desc: &ImportDescriptor) -> Result<(), CoreRpcError> {
    if desc.desc.is_empty() {
        return Err(CoreRpcError::InvalidTarget);
    }
    let has_wildcard = desc.desc.contains('*');
    if desc.label.is_some() && (desc.range.is_some() || has_wildcard || desc.internal == Some(true))
    {
        return Err(CoreRpcError::InvalidTarget);
    }
    validate_range_and_next(desc.range, desc.next_index)
}

/// This checks range ordering, `2^31` index limit, 1M span cap, and `next_index` containment.
fn validate_range_and_next(
    range: Option<(u32, u32)>,
    next_index: Option<u32>,
) -> Result<(), CoreRpcError> {
    if let Some((start, end)) = range {
        if start > end || end > MAX_DERIVATION_INDEX {
            return Err(CoreRpcError::InvalidTarget);
        }
        let span = u64::from(end) - u64::from(start) + 1;
        if span > MAX_IMPORT_RANGE_SPAN {
            return Err(CoreRpcError::InvalidTarget);
        }
        if let Some(next) = next_index {
            if next < start || next > end {
                return Err(CoreRpcError::InvalidTarget);
            }
        }
    } else if let Some(next) = next_index {
        if next > DEFAULT_IMPORT_RANGE_END {
            return Err(CoreRpcError::InvalidTarget);
        }
    }
    Ok(())
}

/// This appends validated optional descriptor fields to the JSON object.
fn push_optional_import_fields(fields: &mut Vec<(String, Value)>, desc: &ImportDescriptor) {
    if let Some(internal) = desc.internal {
        fields.push(("internal".into(), Value::Bool(internal)));
    }
    if let Some((start, end)) = desc.range {
        let pair = vec![
            Value::Number(Number::from(u64::from(start))),
            Value::Number(Number::from(u64::from(end))),
        ];
        fields.push(("range".into(), Value::Array(pair)));
    }
    if let Some(next) = desc.next_index {
        fields.push((
            "next_index".into(),
            Value::Number(Number::from(u64::from(next))),
        ));
    }
    if let Some(label) = &desc.label {
        fields.push(("label".into(), Value::String(label.clone())));
    }
}

/// This parses `importdescriptors` results and requires one result per submitted descriptor.
pub(crate) fn parse_import_results(
    value: &Value,
    expected_len: usize,
) -> Result<Vec<ImportResult>, CoreRpcError> {
    let Value::Array(items) = value else {
        return Err(CoreRpcError::InvalidResponse);
    };
    if items.len() != expected_len {
        return Err(CoreRpcError::InvalidResponse);
    }
    items.iter().map(parse_one_import_result).collect()
}

/// This parses one item from the `importdescriptors` response array.
fn parse_one_import_result(item: &Value) -> Result<ImportResult, CoreRpcError> {
    let success = req_bool(item, "success")?;
    let warnings = parse_optional_warnings(item)?;
    let error = match item.get("error") {
        None | Some(Value::Null) => None,
        Some(err_obj) => {
            let code = req_i64(err_obj, "code")?;
            let msg = sanitize_ascii(req_str(err_obj, "message")?, MAX_IMPORT_NOTE_LEN);
            Some((code, msg))
        }
    };
    if success && error.is_some() {
        return Err(CoreRpcError::InvalidResponse);
    }
    Ok(ImportResult {
        success,
        warnings,
        error,
    })
}

/// This parses an optional `"warnings"` string array from an import result.
fn parse_optional_warnings(item: &Value) -> Result<Vec<String>, CoreRpcError> {
    match item.get("warnings") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|entry| match entry {
                Value::String(text) => Ok(sanitize_ascii(text, MAX_IMPORT_NOTE_LEN)),
                _ => Err(CoreRpcError::InvalidResponse),
            })
            .collect(),
        _ => Err(CoreRpcError::InvalidResponse),
    }
}
