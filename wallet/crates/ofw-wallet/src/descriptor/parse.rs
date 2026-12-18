//! This module parses watch-only descriptors and refuses secret key material.

use std::str::FromStr;

use bitcoin::bip32::{ChildNumber, Fingerprint, Xpub};
use bitcoin::key::{CompressedPublicKey, XOnlyPublicKey};
use bitcoin::secp256k1::PublicKey;
use ofw_codec::hex;

use crate::checksum::{split_trailing_checksum, strip_and_verify_checksum};
use crate::descriptor::{KeyOrigin, KeySpec, ScriptKind, StaticKey, WalletDescriptor};
use crate::{WalletError, WalletNetwork};

/// Maximum accepted descriptor text length in bytes.
const MAX_DESCRIPTOR_LEN: usize = 2_048;

/// Maximum derivation steps allowed in an origin path or public suffix.
const MAX_PATH_STEPS: usize = 16;

/// Parses a single watch-only descriptor string for `expected_net`.
pub(super) fn parse_descriptor(
    text: &str,
    expected_net: WalletNetwork,
) -> Result<WalletDescriptor, WalletError> {
    screen_input(text)?;
    let (body, _) = strip_and_verify_checksum(text)?;
    let (script_kind, inner) = unwrap_function(body)?;
    let (origin, key_expr) = split_origin(inner)?;
    let key = parse_key_spec(key_expr, script_kind, expected_net)?;
    Ok(WalletDescriptor::from_parts(
        expected_net,
        script_kind,
        origin,
        key,
    ))
}

/// Checks the length cap, then refuses extended private keys and WIF secrets anywhere in `text`.
///
/// The scan skips only a well-formed trailing checksum, because a checksum such as `xprvqqqq`
/// looks like a key prefix. Every other byte is scanned, also after any other `#`.
pub(super) fn screen_input(text: &str) -> Result<(), WalletError> {
    if text.is_empty() || text.len() > MAX_DESCRIPTOR_LEN {
        return Err(WalletError::InvalidDescriptor);
    }
    refuse_descriptor_secret(text)
}

/// Refuses secret key material anywhere in descriptor `text`, except in a well-formed trailing
/// checksum.
pub(crate) fn refuse_descriptor_secret(text: &str) -> Result<(), WalletError> {
    let scanned = split_trailing_checksum(text).map_or(text, |(body, _)| body);
    crate::screen::refuse_secret(scanned)
}

/// Strips the outer `tr(...)` or `wpkh(...)` wrapper.
fn unwrap_function(body: &str) -> Result<(ScriptKind, &str), WalletError> {
    if let Some(inner) = body.strip_prefix("tr(").and_then(|s| s.strip_suffix(')')) {
        return Ok((ScriptKind::Tr, inner));
    }
    if let Some(inner) = body.strip_prefix("wpkh(").and_then(|s| s.strip_suffix(')')) {
        return Ok((ScriptKind::Wpkh, inner));
    }
    Err(WalletError::InvalidDescriptor)
}

/// Splits an optional `[fingerprint/path]` origin prefix from the key expression.
fn split_origin(inner: &str) -> Result<(Option<KeyOrigin>, &str), WalletError> {
    let Some(rest) = inner.strip_prefix('[') else {
        return Ok((None, inner));
    };
    let (origin_str, tail) = rest.split_once(']').ok_or(WalletError::InvalidDescriptor)?;
    Ok((Some(parse_origin(origin_str)?), tail))
}

/// Parses `fingerprint(/step)*` inside origin brackets.
fn parse_origin(text: &str) -> Result<KeyOrigin, WalletError> {
    let mut parts = text.split('/');
    let fp_hex = parts.next().ok_or(WalletError::InvalidDescriptor)?;
    if fp_hex.len() != 8 {
        return Err(WalletError::InvalidDescriptor);
    }
    let fingerprint: [u8; 4] = hex::decode(fp_hex)
        .map_err(|_| WalletError::InvalidDescriptor)?
        .try_into()
        .map_err(|_| WalletError::InvalidDescriptor)?;
    let mut path = Vec::new();
    for step in parts {
        if path.len() >= MAX_PATH_STEPS {
            return Err(WalletError::InvalidDescriptor);
        }
        path.push(parse_child_number(step, true)?);
    }
    Ok(KeyOrigin { fingerprint, path })
}

/// Parses either a ranged extended public key or a static public key expression.
fn parse_key_spec(
    expr: &str,
    script_kind: ScriptKind,
    expected_net: WalletNetwork,
) -> Result<KeySpec, WalletError> {
    if expr.contains('/') {
        parse_ranged_key(expr, expected_net)
    } else {
        parse_static_key(expr, script_kind).map(KeySpec::Static)
    }
}

/// Parses `<xpub|tpub>(/step)*(/<a;b>)?/*` with strictly non-hardened derivation.
fn parse_ranged_key(expr: &str, expected_net: WalletNetwork) -> Result<KeySpec, WalletError> {
    let (key_str, suffix) = expr.split_once('/').ok_or(WalletError::InvalidDescriptor)?;
    let xpub = decode_xpub(key_str, expected_net)?;
    let steps: Vec<&str> = suffix.split('/').collect();
    let max_depth = usize::from(xpub.depth).saturating_add(steps.len());
    if steps.len() > MAX_PATH_STEPS + 2
        || steps.last() != Some(&"*")
        || max_depth > usize::from(u8::MAX)
    {
        return Err(WalletError::InvalidDescriptor);
    }
    let mid = &steps[..steps.len() - 1];
    let Some((last, head)) = mid.split_last() else {
        return Ok(KeySpec::ranged(xpub, Vec::new(), None, None));
    };
    let prefix = head
        .iter()
        .map(|s| parse_child_number(s, false))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some((ext, int)) = parse_multipath_step(last)? {
        return Ok(KeySpec::ranged(xpub, prefix, Some(ext), Some(int)));
    }
    let branch = parse_child_number(last, false)?;
    Ok(KeySpec::ranged(xpub, prefix, Some(branch), None))
}

/// Decodes an extended public key with valid BIP-32 master fields for `expected_net`.
fn decode_xpub(key_str: &str, expected_net: WalletNetwork) -> Result<Xpub, WalletError> {
    let xpub = Xpub::from_str(key_str).map_err(|_| WalletError::InvalidDescriptor)?;
    if !has_master_key_fields(&xpub) {
        return Err(WalletError::InvalidDescriptor);
    }
    if xpub.network != expected_net.to_network_kind() {
        return Err(WalletError::WrongNetwork);
    }
    Ok(xpub)
}

/// Reports whether a depth-zero key has the zero parent fingerprint and child number of a BIP-32
/// master key.
///
/// BIP-32 test vector 5 lists depth-zero keys without them as invalid, and Bitcoin Core refuses
/// such keys in `importdescriptors`. Deeper keys always pass this check.
pub(crate) fn has_master_key_fields(xpub: &Xpub) -> bool {
    xpub.depth != 0
        || (xpub.parent_fingerprint == Fingerprint::default()
            && xpub.child_number == ChildNumber::from(0))
}

/// Parses a static 64-hex x-only or 66-hex compressed public key.
fn parse_static_key(expr: &str, script_kind: ScriptKind) -> Result<StaticKey, WalletError> {
    let bytes = hex::decode(expr).map_err(|_| WalletError::InvalidDescriptor)?;
    match (script_kind, bytes.len()) {
        (ScriptKind::Tr, 32) => XOnlyPublicKey::from_slice(&bytes)
            .map(StaticKey::XOnly)
            .map_err(|_| WalletError::InvalidDescriptor),
        (ScriptKind::Tr | ScriptKind::Wpkh, 33) => PublicKey::from_slice(&bytes)
            .map(|pk| StaticKey::Compressed(CompressedPublicKey(pk)))
            .map_err(|_| WalletError::InvalidDescriptor),
        _ => Err(WalletError::InvalidDescriptor),
    }
}

/// Parses a BIP-389 `<a;b>` multipath branch selector with two distinct normal indices.
fn parse_multipath_step(step: &str) -> Result<Option<(ChildNumber, ChildNumber)>, WalletError> {
    let Some(inner) = step.strip_prefix('<').and_then(|s| s.strip_suffix('>')) else {
        return Ok(None);
    };
    let (left, right) = inner
        .split_once(';')
        .ok_or(WalletError::InvalidDescriptor)?;
    if right.contains(';') {
        return Err(WalletError::InvalidDescriptor);
    }
    let ext = parse_child_number(left, false)?;
    let int = parse_child_number(right, false)?;
    if ext == int {
        return Err(WalletError::InvalidDescriptor);
    }
    Ok(Some((ext, int)))
}

/// Parses one decimal BIP-32 child number, permitting hardened steps only when `allow_hardened`.
fn parse_child_number(step: &str, allow_hardened: bool) -> Result<ChildNumber, WalletError> {
    let (hardened, digits) = match step.strip_suffix(['\'', 'h']) {
        Some(rest) => (true, rest),
        None => (false, step),
    };
    if (hardened && !allow_hardened)
        || digits.is_empty()
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(WalletError::InvalidDescriptor);
    }
    let index: u32 = digits.parse().map_err(|_| WalletError::InvalidDescriptor)?;
    if hardened {
        ChildNumber::from_hardened_idx(index).map_err(|_| WalletError::InvalidDescriptor)
    } else {
        ChildNumber::from_normal_idx(index).map_err(|_| WalletError::InvalidDescriptor)
    }
}
