//! The vectors from `wallet-tools/vectors/fido.py`, an implementation apart from this crate.

mod flows;
mod primitives;
mod wycheproof;

use std::collections::BTreeMap;

use ofw_codec::hex;

/// One `[name]` case from a vector file.
pub(super) struct Case {
    pub(super) name: String,
    fields: BTreeMap<String, String>,
}

impl Case {
    pub(super) fn raw(&self, key: &str) -> &str {
        self.fields
            .get(key)
            .unwrap_or_else(|| panic!("missing {key} in {}", self.name))
    }

    pub(super) fn has(&self, key: &str) -> bool {
        self.fields.contains_key(key)
    }

    pub(super) fn hex(&self, key: &str) -> Vec<u8> {
        hex::decode(self.raw(key)).unwrap_or_else(|_| panic!("bad hex {key} in {}", self.name))
    }

    pub(super) fn arr<const N: usize>(&self, key: &str) -> [u8; N] {
        self.hex(key)
            .try_into()
            .unwrap_or_else(|_| panic!("{key} in {} isn't {N} bytes", self.name))
    }

    pub(super) fn u8(&self, key: &str) -> u8 {
        self.raw(key).parse().expect("a u8")
    }
}

/// Parses a vector file into its cases, in file order.
pub(super) fn cases(src: &str) -> Vec<Case> {
    let mut cases: Vec<Case> = Vec::new();
    for line in src.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            cases.push(Case {
                name: name.to_string(),
                fields: BTreeMap::new(),
            });
            continue;
        }
        let (key, value) = line.split_once('=').expect("key = value");
        let case = cases.last_mut().expect("a key after a case header");
        let old = case
            .fields
            .insert(key.trim().to_string(), value.trim().to_string());
        assert!(old.is_none(), "duplicate {key} in {}", case.name);
    }
    assert!(!cases.is_empty());
    cases
}
