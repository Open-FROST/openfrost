//! External independent test-vector suite (design 24).

mod hardware;
mod keychain;
mod keyrings;
mod negative;
mod pending;
mod primitives;
mod protocols;

use std::collections::BTreeMap;

use ofw_codec::hex;

use crate::keys::{BindingAnswer, FactorOutput, KEY_LEN};

pub(super) fn split_outputs(raw: &[u8], name: &str) -> Vec<FactorOutput> {
    assert_eq!(raw.len() % KEY_LEN, 0, "outputs len in {name}");
    raw.chunks_exact(KEY_LEN)
        .map(|chunk| {
            let mut out = FactorOutput::zeroed();
            out.as_mut_bytes().copy_from_slice(chunk);
            out
        })
        .collect()
}

pub(super) fn secret_binding(bytes: [u8; KEY_LEN]) -> BindingAnswer {
    let mut ans = BindingAnswer::zeroed();
    ans.as_mut_bytes().copy_from_slice(&bytes);
    ans
}

/// One parsed `[name]` test case from a vector file.
pub(super) struct Case {
    pub(super) name: String,
    fields: BTreeMap<String, String>,
}

impl Case {
    pub(super) fn raw(&self, key: &str) -> &str {
        self.fields
            .get(key)
            .unwrap_or_else(|| panic!("missing key {key} in case {}", self.name))
    }

    pub(super) fn opt_raw(&self, key: &str) -> Option<&str> {
        self.fields.get(key).map(String::as_str)
    }

    pub(super) fn hex(&self, key: &str) -> Vec<u8> {
        hex::decode(self.raw(key))
            .unwrap_or_else(|err| panic!("invalid hex for {key} in {}: {err:?}", self.name))
    }

    pub(super) fn arr<const N: usize>(&self, key: &str) -> [u8; N] {
        let bytes = self.hex(key);
        bytes.try_into().unwrap_or_else(|v: Vec<u8>| {
            panic!(
                "key {key} in {} had length {}, want {N}",
                self.name,
                v.len()
            )
        })
    }

    pub(super) fn u8(&self, key: &str) -> u8 {
        self.raw(key)
            .parse::<u8>()
            .unwrap_or_else(|_| panic!("invalid u8 for {key} in {}", self.name))
    }

    pub(super) fn u32(&self, key: &str) -> u32 {
        self.raw(key)
            .parse::<u32>()
            .unwrap_or_else(|_| panic!("invalid u32 for {key} in {}", self.name))
    }
}

fn parse_case_line(cases: &mut Vec<Case>, current: &mut Option<Case>, line: &str) {
    if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        if let Some(prev) = current.take() {
            cases.push(prev);
        }
        *current = Some(Case {
            name: name.to_string(),
            fields: BTreeMap::new(),
        });
        return;
    }
    let (key, value) = line
        .split_once('=')
        .unwrap_or_else(|| panic!("malformed vector line: {line}"));
    let case = current.as_mut().expect("key before case header");
    let prev = case
        .fields
        .insert(key.trim().to_string(), value.trim().to_string());
    assert!(prev.is_none(), "duplicate key {key} in {}", case.name);
}

pub(super) fn parse_cases(src: &str) -> Vec<Case> {
    let mut cases = Vec::new();
    let mut current: Option<Case> = None;
    for raw_line in src.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        parse_case_line(&mut cases, &mut current, line);
    }
    if let Some(last) = current {
        cases.push(last);
    }
    assert!(!cases.is_empty(), "vector file contained no cases");
    cases
}
