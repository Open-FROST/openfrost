//! This module parses and builds strict BIP-21 `bitcoin:` payment URIs without floats.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use bitcoin::Address;

use crate::{format_btc, parse_btc_to_sats, WalletError, WalletNetwork, MAX_MONEY};

/// Maximum accepted BIP-21 URI length in bytes.
pub const MAX_BIP21_LEN: usize = 8_192;

/// Uppercase ASCII hexadecimal digits for RFC 3986 percent-encoding.
const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

/// This holds a validated BIP-21 payment request bound to one [`WalletNetwork`].
///
/// Its [`fmt::Debug`] omits the address, label, and message so payment metadata never enters logs.
#[derive(Clone, PartialEq, Eq)]
pub struct Bip21Uri {
    network: WalletNetwork,
    address: Address,
    amount_sats: Option<u64>,
    label: Option<String>,
    message: Option<String>,
}

impl fmt::Debug for Bip21Uri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Bip21Uri")
            .field("network", &self.network)
            .field("has_amount", &self.amount_sats.is_some())
            .field("has_label", &self.label.is_some())
            .field("has_message", &self.message.is_some())
            .finish()
    }
}

impl Bip21Uri {
    /// `new` constructs a validated [`Bip21Uri`] for `network`.
    pub fn new(
        network: WalletNetwork,
        address: Address,
        amount_sats: Option<u64>,
        label: Option<String>,
        message: Option<String>,
    ) -> Result<Self, WalletError> {
        let checked = parse_network_address(&address.to_string(), network)?;
        if amount_sats.is_some_and(|sats| sats > MAX_MONEY) {
            return Err(WalletError::AmountOutOfRange);
        }
        validate_text_field(label.as_deref())?;
        validate_text_field(message.as_deref())?;
        let uri = Self {
            network,
            address: checked,
            amount_sats,
            label,
            message,
        };
        if uri.encode().len() > MAX_BIP21_LEN {
            return Err(WalletError::InvalidUri);
        }
        Ok(uri)
    }

    /// `parse` strictly decodes a BIP-21 `bitcoin:` URI for `expected_net`.
    ///
    /// Unknown `req-*` parameters fail closed with [`WalletError::UnknownRequiredParam`].
    pub fn parse(uri: &str, expected_net: WalletNetwork) -> Result<Self, WalletError> {
        if uri.is_empty() || uri.len() > MAX_BIP21_LEN || has_forbidden_uri_bytes(uri) {
            return Err(WalletError::InvalidUri);
        }
        let (addr_str, query) = split_address_and_query(strip_scheme(uri)?)?;
        let address = parse_network_address(addr_str, expected_net)?;
        let (amount_sats, label, message) = match query {
            Some(q) => parse_query(q)?,
            None => (None, None, None),
        };
        let parsed = Self {
            network: expected_net,
            address,
            amount_sats,
            label,
            message,
        };
        if parsed.encode().len() > MAX_BIP21_LEN {
            return Err(WalletError::InvalidUri);
        }
        Ok(parsed)
    }

    /// `network` returns the validated Bitcoin network.
    pub const fn network(&self) -> WalletNetwork {
        self.network
    }

    /// `address` borrows the validated destination address.
    pub fn address(&self) -> &Address {
        &self.address
    }

    /// `amount_sats` returns the optional payment amount in satoshis.
    pub const fn amount_sats(&self) -> Option<u64> {
        self.amount_sats
    }

    /// `label` borrows the optional payment label.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// `message` borrows the optional payment message.
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// `encode` formats this payment request as a canonical RFC 3986 BIP-21 URI.
    pub fn encode(&self) -> String {
        let mut out = format!("bitcoin:{}", self.address);
        let mut sep = '?';
        if let Some(sats) = self.amount_sats {
            out.push_str(&format!("{sep}amount={}", format_btc(sats)));
            sep = '&';
        }
        if let Some(label) = &self.label {
            push_encoded_param(&mut out, &mut sep, "label", label);
        }
        if let Some(message) = &self.message {
            push_encoded_param(&mut out, &mut sep, "message", message);
        }
        out
    }
}

impl fmt::Display for Bip21Uri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.encode())
    }
}

fn has_forbidden_uri_bytes(uri: &str) -> bool {
    uri.bytes()
        .any(|b| b < 0x20 || b == 0x7f || b == b'#' || b.is_ascii_whitespace())
}

fn strip_scheme(uri: &str) -> Result<&str, WalletError> {
    uri.get(..8)
        .filter(|p| p.eq_ignore_ascii_case("bitcoin:"))
        .map(|_| &uri[8..])
        .ok_or(WalletError::InvalidUri)
}

fn split_address_and_query(rest: &str) -> Result<(&str, Option<&str>), WalletError> {
    match rest.split_once('?') {
        Some((addr, q)) if !addr.is_empty() && !q.is_empty() => Ok((addr, Some(q))),
        None if !rest.is_empty() => Ok((rest, None)),
        _ => Err(WalletError::InvalidUri),
    }
}

fn parse_network_address(addr: &str, expected: WalletNetwork) -> Result<Address, WalletError> {
    if is_mixed_case_bech32(addr) {
        return Err(WalletError::InvalidAddress);
    }
    let unchecked = Address::from_str(addr).map_err(|_| WalletError::InvalidAddress)?;
    let btc_net = expected.to_bitcoin_network();
    if !unchecked.is_valid_for_network(btc_net) {
        return Err(WalletError::WrongNetwork);
    }
    unchecked
        .require_network(btc_net)
        .map_err(|_| WalletError::InvalidAddress)
}

fn is_mixed_case_bech32(addr: &str) -> bool {
    let lo = addr.to_ascii_lowercase();
    let is_b32 = lo.starts_with("bc1") || lo.starts_with("tb1") || lo.starts_with("bcrt1");
    is_b32
        && addr.bytes().any(|b| b.is_ascii_lowercase())
        && addr.bytes().any(|b| b.is_ascii_uppercase())
}

type QueryFields = (Option<u64>, Option<String>, Option<String>);

fn parse_query(query: &str) -> Result<QueryFields, WalletError> {
    let mut fields = (None, None, None);
    let mut seen_keys = BTreeSet::new();
    for pair in query.split('&') {
        let (raw_key, raw_val) = pair
            .split_once('=')
            .map_or((pair, None), |(k, v)| (k, Some(v)));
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
        ("amount", Some(v)) => out.0 = Some(parse_btc_to_sats(v)?),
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

fn validate_text_field(text: Option<&str>) -> Result<(), WalletError> {
    let Some(v) = text else {
        return Ok(());
    };
    let bad_ctrl = v.bytes().any(|b| b < 0x20 || b == 0x7f) || v.chars().any(|c| {
        matches!(
            c,
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}'
        )
    });
    if v.len() > MAX_BIP21_LEN || bad_ctrl {
        return Err(WalletError::InvalidUri);
    }
    if crate::descriptor::contains_secret_key_material(v) {
        return Err(WalletError::PrivateKeyRefused);
    }
    Ok(())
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

fn push_encoded_param(out: &mut String, sep: &mut char, key: &str, value: &str) {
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
