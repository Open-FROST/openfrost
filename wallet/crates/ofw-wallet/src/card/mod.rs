//! This module parses and exports public version-1 OpenFROST wallet cards.

mod parse;

use std::collections::BTreeSet;
use std::fmt;

use ofw_codec::hex;
use ofw_json::{Number, Value};

use crate::bip329::record_to_value;
use crate::{LabelStore, WalletDescriptor, WalletError, WalletNetwork};

/// Supported public wallet card schema version.
pub const WALLET_CARD_VERSION: u64 = 1;

/// Maximum byte length of a public wallet card JSON document (2 MiB).
pub const MAX_CARD_BYTES: usize = 2 * 1024 * 1024;

/// Maximum signer count accepted in a public wallet card.
pub const MAX_CARD_SIGNERS: usize = 64;

/// Maximum byte length of a wallet or signer display name.
pub(super) const MAX_NAME_BYTES: usize = 128;

/// This describes one public signer entry inside a [`WalletCard`].
///
/// Its [`fmt::Debug`] omits signer names, kinds, manufacturers, ids, and fingerprints to keep
/// metadata out of logs.
#[derive(Clone, PartialEq, Eq)]
pub struct CardSigner {
    /// This is the unique signer slot identifier inside the wallet.
    pub slot: u16,
    /// This is the user-chosen signer display name.
    pub name: String,
    /// This is the signer kind, such as `"frostsnap"`, `"phone"`, or `"nostr"`.
    pub kind: String,
    /// This is the signer's manufacturer, such as `"Frostsnap"` or `"OpenFROST"`.
    pub manufacturer: String,
    /// This is the manufacturer's stable identifier of the signer device or app.
    pub id: String,
    /// This is the optional 4-byte key fingerprint of the signer.
    pub fingerprint: Option<[u8; 4]>,
}

impl fmt::Debug for CardSigner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CardSigner")
            .field("slot", &self.slot)
            .field("has_fingerprint", &self.fingerprint.is_some())
            .finish()
    }
}

/// This holds a public watch-only wallet card with no secrets.
///
/// Its [`fmt::Debug`] omits the wallet name, descriptor, signer names, and embedded labels.
#[derive(Clone, PartialEq, Eq)]
pub struct WalletCard {
    /// This is the schema version, always `1`.
    pub version: u64,
    /// This is the display name of the wallet.
    pub name: String,
    /// This is the lifetime network of the wallet.
    pub network: WalletNetwork,
    /// This is the optional `(t, n)` FROST signing threshold (`1 <= t <= n`).
    pub threshold: Option<(u16, u16)>,
    /// This is the watch-only output descriptor.
    pub descriptor: WalletDescriptor,
    /// This is the block height at or before the wallet's first transaction.
    pub birthday_height: u64,
    /// These are the public signer entries with unique slot ids.
    pub signers: Vec<CardSigner>,
    /// These are optional embedded BIP-329 labels and coin-freeze flags.
    pub labels: Option<LabelStore>,
}

impl fmt::Debug for WalletCard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WalletCard")
            .field("version", &self.version)
            .field("network", &self.network)
            .field("threshold", &self.threshold)
            .field("birthday_height", &self.birthday_height)
            .field("signer_count", &self.signers.len())
            .field("has_labels", &self.labels.is_some())
            .finish()
    }
}

impl WalletCard {
    /// `parse_json` strictly validates a version-1 public wallet card for `expected_net`.
    pub fn parse_json(json_text: &str, expected_net: WalletNetwork) -> Result<Self, WalletError> {
        parse::parse_card_json(json_text, expected_net)
    }

    /// `validate` enforces version, network match, names, threshold, unique signers, and size cap.
    pub fn validate(&self) -> Result<(), WalletError> {
        self.to_json().map(drop)
    }

    /// `to_json` validates every card invariant and then encodes deterministic compact JSON.
    ///
    /// This is the only public card encoder, so no public path emits a card that
    /// [`WalletCard::parse_json`] refuses.
    pub fn to_json(&self) -> Result<String, WalletError> {
        self.refuse_text_secrets()?;
        self.check_fields()?;
        let json = self.encode();
        if json.len() > MAX_CARD_BYTES {
            return Err(WalletError::InvalidWalletCard);
        }
        Ok(json)
    }

    /// Scans every text field for secrets before any other check.
    ///
    /// The descriptor and the labels got their scan when they were parsed or set.
    fn refuse_text_secrets(&self) -> Result<(), WalletError> {
        let signer_texts = self
            .signers
            .iter()
            .flat_map(|s| [&s.name, &s.kind, &s.manufacturer, &s.id]);
        std::iter::once(&self.name)
            .chain(signer_texts)
            .try_for_each(|text| crate::screen::refuse_secret(text))
    }

    /// Checks every field invariant except the encoded size cap.
    fn check_fields(&self) -> Result<(), WalletError> {
        if self.version != WALLET_CARD_VERSION {
            return Err(WalletError::InvalidWalletCard);
        }
        if self.network != self.descriptor.network() {
            return Err(WalletError::WrongNetwork);
        }
        validate_name(&self.name)?;
        validate_threshold_and_signers(self.threshold, &self.signers)?;
        if self
            .labels
            .as_ref()
            .is_some_and(|l| l.network() != self.network)
        {
            return Err(WalletError::WrongNetwork);
        }
        Ok(())
    }

    /// Encodes this card as deterministic compact JSON without checking the card.
    fn encode(&self) -> String {
        let mut fields = vec![
            ("version".into(), Value::Number(Number::from(self.version))),
            ("name".into(), Value::String(self.name.clone())),
            (
                "network".into(),
                Value::String(self.network.as_str().into()),
            ),
            (
                "descriptor".into(),
                Value::String(self.descriptor.to_canonical_string()),
            ),
            (
                "birthday_height".into(),
                Value::Number(Number::from(self.birthday_height)),
            ),
        ];
        push_card_tail_fields(&mut fields, self);
        Value::Object(fields).to_string()
    }
}

/// Checks one card text field. The caller has already scanned the field for secrets.
fn validate_name(raw: &str) -> Result<String, WalletError> {
    let hidden = crate::text::has_hidden_controls(raw);
    if raw.len() > MAX_NAME_BYTES || raw.trim().is_empty() || hidden {
        return Err(WalletError::InvalidWalletCard);
    }
    Ok(raw.to_owned())
}

fn validate_threshold_and_signers(
    threshold: Option<(u16, u16)>,
    signers: &[CardSigner],
) -> Result<(), WalletError> {
    if signers.len() > MAX_CARD_SIGNERS {
        return Err(WalletError::InvalidWalletCard);
    }
    // Each signer is a distinct device and the list names all n devices, so 1 <= t <= n holds
    // for the number of distinct signers too.
    if let Some((t, n)) = threshold {
        if t == 0 || t > n || signers.len() != usize::from(n) {
            return Err(WalletError::InvalidWalletCard);
        }
    }
    let (mut seen_slots, mut seen_devices) = (BTreeSet::new(), BTreeSet::new());
    for signer in signers {
        for text in [&signer.name, &signer.kind, &signer.manufacturer, &signer.id] {
            validate_name(text)?;
        }
        if !signer.manufacturer.is_ascii() || !signer.id.is_ascii() {
            return Err(WalletError::InvalidWalletCard);
        }
        if !seen_slots.insert(signer.slot) || !seen_devices.insert(device_identity(signer)) {
            return Err(WalletError::InvalidWalletCard);
        }
    }
    Ok(())
}

/// Returns the ASCII manufacturer and id that name one device, trimmed and in lowercase.
///
/// Both fields are ASCII, so lowercase ASCII is a complete caseless comparison. Two spellings of
/// one device that differ only in case or outer spaces get the same identity.
fn device_identity(signer: &CardSigner) -> (String, String) {
    (
        signer.manufacturer.trim().to_ascii_lowercase(),
        signer.id.trim().to_ascii_lowercase(),
    )
}

fn push_card_tail_fields(fields: &mut Vec<(String, Value)>, card: &WalletCard) {
    if let Some((t, n)) = card.threshold {
        fields.push((
            "threshold".into(),
            Value::Object(vec![
                ("t".into(), Value::Number(Number::from(u64::from(t)))),
                ("n".into(), Value::Number(Number::from(u64::from(n)))),
            ]),
        ));
    }
    fields.push((
        "signers".into(),
        Value::Array(card.signers.iter().map(signer_to_value).collect()),
    ));
    if let Some(store) = &card.labels {
        let items = store.records().map(record_to_value).collect();
        fields.push(("labels".into(), Value::Array(items)));
    }
}

fn signer_to_value(signer: &CardSigner) -> Value {
    let mut fields = vec![
        (
            "slot".into(),
            Value::Number(Number::from(u64::from(signer.slot))),
        ),
        ("name".into(), Value::String(signer.name.clone())),
        ("kind".into(), Value::String(signer.kind.clone())),
        (
            "manufacturer".into(),
            Value::String(signer.manufacturer.clone()),
        ),
        ("id".into(), Value::String(signer.id.clone())),
    ];
    if let Some(fp) = signer.fingerprint {
        fields.push(("fingerprint".into(), Value::String(hex::encode(&fp))));
    }
    Value::Object(fields)
}
