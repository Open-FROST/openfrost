//! This module parses and encodes BIP-21 query parameters under the RFC 3986 `qchar` grammar.

use std::collections::BTreeSet;

use ofw_secret::Secret;

use crate::bip21::validate_text_field;
use crate::{parse_btc_to_sats, WalletError};

/// Uppercase ASCII hexadecimal digits for RFC 3986 percent-encoding.
const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

pub(super) type QueryFields = (Option<u64>, Option<String>, Option<String>);

pub(super) fn parse_query(query: &str) -> Result<QueryFields, WalletError> {
    let mut fields = (None, None, None);
    let mut seen_keys = BTreeSet::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (raw_key, raw_val) = pair
            .split_once('=')
            .map_or((pair, None), |(k, v)| (k, Some(v)));
        if !is_qchars(raw_key) || !raw_val.is_none_or(is_qchars) {
            return Err(WalletError::InvalidUri);
        }
        let key = percent_decode(raw_key)?;
        if key.is_empty() {
            return Err(WalletError::InvalidUri);
        }
        if key.starts_with("req-") {
            return Err(WalletError::UnknownRequiredParam);
        }
        if !seen_keys.insert(key.clone()) {
            return Err(WalletError::InvalidUri);
        }
        apply_query_pair(&key, raw_val, &mut fields)?;
    }
    Ok(fields)
}

fn apply_query_pair(
    key: &str,
    raw_val: Option<&str>,
    out: &mut QueryFields,
) -> Result<(), WalletError> {
    match (key, raw_val) {
        ("amount", Some(v)) => {
            let decoded = percent_decode(v)?;
            out.0 = Some(parse_btc_to_sats(&canonical_amount(&decoded)?)?);
        }
        ("label", Some(v)) => {
            let s = percent_decode(v)?;
            validate_text_field(Some(&s))?;
            out.1 = Some(s);
        }
        ("message", Some(v)) => {
            let s = percent_decode(v)?;
            validate_text_field(Some(&s))?;
            out.2 = Some(s);
        }
        ("amount" | "label" | "message", None) => return Err(WalletError::InvalidUri),
        (_, Some(v)) => {
            let _ = percent_decode(v)?;
        }
        (_, None) => {}
    }
    Ok(())
}

/// Rewrites a BIP-21 amount in the canonical decimal form that [`parse_btc_to_sats`] reads.
///
/// The BIP-21 grammar `*digit [ "." *digit ]` allows leading zeros, a missing integer part, and a
/// missing fraction, as in `00.50`, `.5`, and `5.`. The result drops only zeros without value, so
/// the precision and range checks still apply. An amount needs at least one digit.
fn canonical_amount(raw: &str) -> Result<String, WalletError> {
    let (whole, frac) = raw.split_once('.').unwrap_or((raw, ""));
    let all_digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(whole) || !all_digits(frac) || whole.len() + frac.len() == 0 {
        return Err(WalletError::InvalidAmount);
    }
    let whole = match whole.trim_start_matches('0') {
        "" => "0",
        digits => digits,
    };
    Ok(match frac.trim_end_matches('0') {
        "" => whole.to_owned(),
        digits => format!("{whole}.{digits}"),
    })
}

/// Reports whether every byte of a raw query name or value is a BIP-21 `qchar` or a `%` escape.
///
/// BIP-21 allows RFC 3986 unreserved bytes, percent escapes, and `!$'()*+,;:@/?`. A raw `=`, `&`,
/// `#`, space, quote, or non-ASCII byte must arrive percent-encoded.
fn is_qchars(raw: &str) -> bool {
    raw.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-._~%!$'()*+,;:@/?".contains(&b))
}

/// Scans the address and every query name and value of `uri` before any other check.
///
/// The scan decodes percent escapes leniently, so `%00`, a bad escape, or bytes that aren't UTF-8
/// can't hide a secret. The strict decoder still refuses such input after the scan.
pub(super) fn refuse_uri_secrets(uri: &str) -> Result<(), WalletError> {
    let rest = super::strip_scheme(uri).unwrap_or(uri);
    let (address, query) = rest.split_once('?').unwrap_or((rest, ""));
    let names_and_values = query.split('&').flat_map(|pair| {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        [name, value]
    });
    std::iter::once(address)
        .chain(names_and_values)
        .try_for_each(refuse_decoded_secret)
}

/// Decodes `raw` leniently into a wiped buffer and refuses it when it holds secret key material.
///
/// The copy turns each byte outside ASCII into a space. The scan splits tokens at every byte that
/// isn't an ASCII letter or digit, so the copy keeps every token and is always valid UTF-8.
fn refuse_decoded_secret(raw: &str) -> Result<(), WalletError> {
    let bytes = raw.as_bytes();
    let mut decoded = Secret::zeroed(bytes.len());
    let (mut len, mut idx) = (0, 0);
    while idx < bytes.len() {
        let escaped = bytes.get(idx + 1..idx + 3).filter(|_| bytes[idx] == b'%');
        let (byte, width) = escaped
            .and_then(escaped_byte)
            .map_or((bytes[idx], 1), |b| (b, 3));
        decoded.as_mut_bytes()[len] = if byte.is_ascii() { byte } else { b' ' };
        (len, idx) = (len + 1, idx + width);
    }
    let text = std::str::from_utf8(&decoded.as_bytes()[..len]).unwrap_or_default();
    crate::screen::refuse_secret(text)
}

/// Returns the byte that two hexadecimal digits name.
fn escaped_byte(digits: &[u8]) -> Option<u8> {
    let hi = hex_nibble(digits[0]).ok()?;
    let lo = hex_nibble(digits[1]).ok()?;
    Some((hi << 4) | lo)
}

fn percent_decode(input: &str) -> Result<String, WalletError> {
    let bytes = input.as_bytes();
    let (mut out, mut idx) = (Vec::with_capacity(bytes.len()), 0);
    while idx < bytes.len() {
        if bytes[idx] == b'%' {
            let hi = hex_nibble(*bytes.get(idx + 1).ok_or(WalletError::InvalidUri)?)?;
            let lo = hex_nibble(*bytes.get(idx + 2).ok_or(WalletError::InvalidUri)?)?;
            let decoded = (hi << 4) | lo;
            if decoded == 0 {
                return Err(WalletError::InvalidUri);
            }
            out.push(decoded);
            idx += 3;
        } else {
            out.push(bytes[idx]);
            idx += 1;
        }
    }
    String::from_utf8(out).map_err(|_| WalletError::InvalidUri)
}

fn hex_nibble(byte: u8) -> Result<u8, WalletError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(WalletError::InvalidUri),
    }
}

pub(super) fn push_encoded_param(out: &mut String, sep: &mut char, key: &str, value: &str) {
    out.push_str(&format!("{sep}{key}="));
    *sep = '&';
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX_UPPER[usize::from(byte >> 4)]));
            out.push(char::from(HEX_UPPER[usize::from(byte & 0x0f)]));
        }
    }
}
