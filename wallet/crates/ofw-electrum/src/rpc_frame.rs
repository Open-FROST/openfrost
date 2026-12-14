//! This module validates JSON-RPC 2.0 response and notification envelopes.

use ofw_json::{Limits as JsonLimits, Number, Value};

use crate::parse::{parse_header_tip, parse_optional_status};
use crate::{ElectrumError, HeaderTip, ScriptHash, StatusHash};

/// `IncomingFrame` is one validated JSON-RPC message decoded from a single wire line.
pub(crate) enum IncomingFrame {
    /// A JSON-RPC response matching the pending request ID.
    Response(Result<Value, ElectrumError>),
    /// A server-pushed Electrum subscription notification.
    Notification(RawNotification),
}

/// `RawNotification` holds a decoded notification before subscription-set verification.
pub(crate) enum RawNotification {
    /// A `blockchain.headers.subscribe` push carrying the new tip header.
    Header(HeaderTip),
    /// A `blockchain.scripthash.subscribe` push carrying the scripthash and status digest.
    ScriptHash {
        scripthash: ScriptHash,
        status: Option<StatusHash>,
    },
}

/// Encodes one compact single-line JSON-RPC 2.0 request object.
pub(crate) fn encode_request(id: u64, method: &str, params: Vec<Value>) -> String {
    Value::Object(vec![
        ("jsonrpc".to_owned(), Value::String("2.0".to_owned())),
        ("id".to_owned(), Value::Number(Number::from(id))),
        ("method".to_owned(), Value::String(method.to_owned())),
        ("params".to_owned(), Value::Array(params)),
    ])
    .to_string()
}

/// `parse_incoming_frame` parses one wire line and enforces JSON-RPC 2.0 direction and ID rules.
pub(crate) fn parse_incoming_frame(
    line: &[u8],
    limits: JsonLimits,
    expected_id: Option<u64>,
) -> Result<IncomingFrame, ElectrumError> {
    let value = ofw_json::parse(line, limits)?;
    match value {
        Value::Array(_) => Err(ElectrumError::UnexpectedBatch),
        Value::Object(members) => classify_object(members, expected_id),
        _ => Err(ElectrumError::Protocol),
    }
}

/// Splits a top-level JSON object into either a notification or a response.
fn classify_object(
    members: Vec<(String, Value)>,
    expected_id: Option<u64>,
) -> Result<IncomingFrame, ElectrumError> {
    let obj = Value::Object(members);
    check_jsonrpc_version(&obj)?;
    if obj.get("method").is_some() {
        return decode_notification(&obj).map(IncomingFrame::Notification);
    }
    decode_response(obj, expected_id).map(IncomingFrame::Response)
}

/// Refuses any present `"jsonrpc"` field whose value is not `"2.0"`.
fn check_jsonrpc_version(obj: &Value) -> Result<(), ElectrumError> {
    match obj.get("jsonrpc") {
        None => Ok(()),
        Some(Value::String(version)) if version == "2.0" => Ok(()),
        Some(_) => Err(ElectrumError::Protocol),
    }
}

/// Decodes a server notification while rejecting server-to-client RPC requests that carry `"id"`.
fn decode_notification(obj: &Value) -> Result<RawNotification, ElectrumError> {
    if obj.get("id").is_some() || obj.get("result").is_some() || obj.get("error").is_some() {
        return Err(ElectrumError::Protocol);
    }
    let Some(Value::String(method)) = obj.get("method") else {
        return Err(ElectrumError::Protocol);
    };
    let Some(Value::Array(params)) = obj.get("params") else {
        return Err(ElectrumError::Protocol);
    };
    match method.as_str() {
        "blockchain.headers.subscribe" => decode_header_notification(params),
        "blockchain.scripthash.subscribe" => decode_scripthash_notification(params),
        _ => Err(ElectrumError::UnsolicitedSubscription),
    }
}

/// Decodes a 1-element `blockchain.headers.subscribe` notification parameter list.
fn decode_header_notification(params: &[Value]) -> Result<RawNotification, ElectrumError> {
    let [tip] = params else {
        return Err(ElectrumError::Protocol);
    };
    Ok(RawNotification::Header(parse_header_tip(tip)?))
}

/// Decodes a 2-element `blockchain.scripthash.subscribe` notification parameter list.
fn decode_scripthash_notification(params: &[Value]) -> Result<RawNotification, ElectrumError> {
    let [sh_val, status_val] = params else {
        return Err(ElectrumError::Protocol);
    };
    let Value::String(sh_hex) = sh_val else {
        return Err(ElectrumError::Protocol);
    };
    let scripthash = ScriptHash::from_hex(sh_hex)?;
    let status = parse_optional_status(status_val)?;
    Ok(RawNotification::ScriptHash { scripthash, status })
}

/// Validates a JSON-RPC response ID and mutual exclusion of `"result"` and `"error"`.
fn decode_response(
    obj: Value,
    expected_id: Option<u64>,
) -> Result<Result<Value, ElectrumError>, ElectrumError> {
    let want_id = expected_id.ok_or(ElectrumError::IdMismatch)?;
    match obj.get("id") {
        Some(Value::Number(num)) if num.as_u64() == Some(want_id) => {}
        _ => return Err(ElectrumError::IdMismatch),
    }
    let Value::Object(members) = obj else {
        return Err(ElectrumError::Protocol);
    };
    extract_result_or_error(members)
}

/// Extracts strictly one of `"result"` or `"error"` from validated response object members.
fn extract_result_or_error(
    members: Vec<(String, Value)>,
) -> Result<Result<Value, ElectrumError>, ElectrumError> {
    let mut result_val = None;
    let mut error_val = None;
    for (key, value) in members {
        if key == "result" {
            result_val = Some(value);
        } else if key == "error" {
            error_val = Some(value);
        }
    }
    match (result_val, error_val) {
        (Some(result), None) => Ok(Ok(result)),
        (None, Some(err_obj)) => Ok(Err(parse_rpc_error(&err_obj)?)),
        _ => Err(ElectrumError::Protocol),
    }
}

/// Parses a JSON-RPC 2.0 error object with integer `code` and string `message`.
fn parse_rpc_error(err_val: &Value) -> Result<ElectrumError, ElectrumError> {
    let Some(Value::Number(code_num)) = err_val.get("code") else {
        return Err(ElectrumError::Protocol);
    };
    let code = code_num.as_i64().ok_or(ElectrumError::Protocol)?;
    let Some(Value::String(message)) = err_val.get("message") else {
        return Err(ElectrumError::Protocol);
    };
    Ok(ElectrumError::rpc(code, message))
}
