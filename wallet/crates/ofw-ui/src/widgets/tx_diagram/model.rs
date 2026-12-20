//! This module defines [`TxModel`], [`TxInput`], [`TxOutput`], [`TxFee`] and exact integer fee
//! calculation for [`super::TxDiagram`].

use ofw_font::display_safe;

use crate::access::A11yValue;
use crate::access_escape::a11y_label;
use crate::widgets::sats::{
    amount_text, checked_sum_sats, format_btc_sats, format_fee_rate_tenths, sats_a11y_value,
    MAX_BTC_SATS,
};

/// This constant caps visual flow boxes and curves per side to bound rendering work.
pub const MAX_VISUAL_FLOW_NODES: usize = 32;
/// This constant caps the entries `Linear details` holds on one page. An input or output entry
/// holds its amount and its identifiers as text nodes beneath it.
pub const MAX_A11Y_DETAIL_NODES: usize = 128;
pub(super) const MAX_LABEL_CHARS: usize = 160;
/// This constant caps the characters a box line shows of an address or script, and the
/// characters one identifier node of `Linear details` holds.
pub(super) const MAX_SCRIPT_CHARS: usize = 65_536;

/// `TxInput` describes one transaction input rendered in [`super::TxDiagram`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxInput {
    /// This text holds the `txid:vout` outpoint string.
    pub outpoint: String,
    /// This optional amount holds the previous output value in satoshis, or `None` when unknown.
    pub value_sats: Option<u64>,
    /// This text holds the spent address or script representation.
    pub address_or_script: String,
    /// This optional text holds an untrusted wallet label before sanitization.
    pub label: Option<String>,
    /// This field holds the input `nSequence` value.
    pub sequence: u32,
    /// This optional text holds the signing sighash type when known.
    pub sighash_type: Option<String>,
}

/// `TxOutput` describes one transaction output rendered in [`super::TxDiagram`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxOutput {
    /// This zero-based index identifies the output inside the transaction.
    pub index: usize,
    /// This amount holds the output value in satoshis.
    pub value_sats: u64,
    /// This optional text holds the standard address when representable.
    pub address: Option<String>,
    /// This text holds the complete hexadecimal scriptPubKey.
    pub script_hex: String,
    /// This flag marks outputs that OpenFROST Wallet believes are change.
    pub is_inferred_change: bool,
    /// This optional text holds an untrusted wallet label before sanitization.
    pub label: Option<String>,
}

/// `TxFee` records the exact integer fee status derived from inputs and outputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TxFee {
    /// Every input had a valid amount and the fee equals `inputs - outputs` in satoshis.
    Known(u64),
    /// At least one input lacked a value or the input list was empty, with no invalid amounts.
    Unknown,
    /// Amounts overflowed, exceeded 21,000,000 BTC or outputs exceeded inputs.
    Invalid(&'static str),
}

/// `TxModel` holds the validated transaction data rendered by [`super::TxDiagram`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxModel {
    /// This field holds the transaction version number.
    pub version: i32,
    /// This field holds the transaction lock time.
    pub lock_time: u32,
    /// This flag reports whether replace-by-fee is signalled.
    pub rbf_signaled: bool,
    /// This optional field holds the transaction weight in weight units.
    pub weight_wu: Option<u64>,
    /// This list holds all transaction inputs in order.
    pub inputs: Vec<TxInput>,
    /// This list holds all transaction outputs in order.
    pub outputs: Vec<TxOutput>,
    /// This list holds wallet warnings attached to the transaction.
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub(super) struct BoxLines {
    pub(super) primary: String,
    pub(super) tag: Option<String>,
    pub(super) amount: String,
    /// `is_label` marks `amount` as a pager's label, which wraps like any text instead of by the
    /// whole-amount rule.
    pub(super) is_label: bool,
}

/// `compute_fee` computes the exact integer fee in satoshis without floats. Invalid sums take
/// precedence over missing input amounts regardless of input order.
pub fn compute_fee(inputs: &[TxInput], outputs: &[TxOutput]) -> TxFee {
    let Some(out_sum) = checked_sum_sats(outputs.iter().map(|o| o.value_sats)) else {
        return TxFee::Invalid("Output sum exceeds 21,000,000 BTC");
    };
    let mut in_sum = 0_u64;
    let mut has_unknown = inputs.is_empty();
    for inp in inputs {
        match inp.value_sats {
            Some(val) => {
                let Some(next) = in_sum.checked_add(val).filter(|&s| s <= MAX_BTC_SATS) else {
                    return TxFee::Invalid("Input sum exceeds 21,000,000 BTC");
                };
                in_sum = next;
            }
            None => has_unknown = true,
        }
    }
    if has_unknown {
        return TxFee::Unknown;
    }
    match in_sum.checked_sub(out_sum) {
        Some(fee) => TxFee::Known(fee),
        None => TxFee::Invalid("Outputs exceed inputs"),
    }
}

pub(super) fn fee_a11y_parts(model: &TxModel) -> (A11yValue, Option<String>) {
    match compute_fee(&model.inputs, &model.outputs) {
        TxFee::Known(sats) => (
            sats_a11y_value(Some(sats)),
            model
                .weight_wu
                .and_then(|w| format_fee_rate_tenths(sats, w)),
        ),
        TxFee::Unknown => (A11yValue::unknown_int(), Some("Fee unknown.".to_string())),
        fee @ TxFee::Invalid(_) => {
            let (text, _) = fee_display_parts(fee, model.weight_wu);
            (A11yValue::Int { value: None, text }, None)
        }
    }
}

pub(super) fn fee_display_parts(fee: TxFee, weight_wu: Option<u64>) -> (String, Option<String>) {
    match fee {
        TxFee::Known(sats) => {
            let base = format!("Fee {}", format_btc_sats(sats));
            let rate = weight_wu.and_then(|w| format_fee_rate_tenths(sats, w));
            (base, rate)
        }
        TxFee::Unknown => ("Fee unknown".to_string(), None),
        TxFee::Invalid(reason) => (format!("Fee invalid. {reason}"), None),
    }
}

/// `empty_side_lines` gives the lines of the one box a side with no entries shows, for inputs
/// when `inputs` holds and for outputs otherwise. Layout measures and paint draws these lines.
pub(super) fn empty_side_lines(inputs: bool) -> BoxLines {
    let (primary, amount) = if inputs {
        ("No inputs", "Amount unknown")
    } else {
        ("No outputs", "0.00000000 BTC")
    };
    BoxLines {
        primary: primary.into(),
        tag: None,
        amount: amount.into(),
        is_label: false,
    }
}

pub(super) fn input_box_lines(inp: &TxInput) -> BoxLines {
    let primary = primary_line(&inp.outpoint, MAX_LABEL_CHARS, "Input");
    let tag = inp
        .label
        .as_deref()
        .map(|l| crate::access_escape::paint_label(l, MAX_LABEL_CHARS))
        .filter(|s| !s.trim().is_empty())
        .map(|lbl| format!("Wallet label, {lbl}"));
    let amount = amount_text(inp.value_sats, "Amount unknown");
    BoxLines {
        primary,
        tag,
        amount,
        is_label: false,
    }
}

pub(super) fn output_box_lines(out: &TxOutput) -> BoxLines {
    let primary = out
        .address
        .as_deref()
        .map(|a| primary_line(a, MAX_SCRIPT_CHARS, ""))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| primary_line(&out.script_hex, MAX_SCRIPT_CHARS, "Output script"));
    let lbl = out
        .label
        .as_deref()
        .map(|l| crate::access_escape::paint_label(l, MAX_LABEL_CHARS))
        .filter(|s| !s.trim().is_empty());
    let tag = match (out.is_inferred_change, lbl) {
        (true, Some(l)) => Some(format!("Believed change · Wallet label, {l}")),
        (true, None) => Some("Believed change".to_string()),
        (false, Some(l)) => Some(format!("Wallet label, {l}")),
        (false, None) => None,
    };
    let amount = amount_text(Some(out.value_sats), "Amount unknown");
    BoxLines {
        primary,
        tag,
        amount,
        is_label: false,
    }
}

pub(super) fn tx_meta_line(model: &TxModel) -> String {
    let rbf = if model.rbf_signaled {
        "RBF on"
    } else {
        "RBF off"
    };
    format!("v{} · lock {} · {rbf}", model.version, model.lock_time)
}

pub(super) fn safe_or(raw: &str, fallback: &str) -> String {
    let safe = crate::access_escape::paint_label(raw, MAX_LABEL_CHARS);
    if safe.trim().is_empty() {
        fallback.to_string()
    } else {
        safe
    }
}

/// Skip leading spaces before applying either cap. Controls and line separators
/// paint as visible lozenges, even when Unicode classifies them as whitespace.
pub(super) fn identifier_text(raw: &str) -> &str {
    raw.trim_start_matches(crate::access_escape::label_space)
}

fn primary_line(raw: &str, cap: usize, fallback: &str) -> String {
    let mut safe = display_safe(identifier_text(raw), cap + 1);
    if safe.is_empty() {
        return fallback.to_string();
    }
    if safe.chars().count() > cap {
        let end = complete_prefix(&safe, cap - 1).len();
        safe.truncate(end);
        safe.push('…');
    }
    safe
}

/// In an already sanitized line, a character that changes when shown alone
/// needs its preceding base. Keep the pair on the same side of the cut.
pub(super) fn complete_prefix(safe: &str, max: usize) -> &str {
    let Some((end, next)) = safe.char_indices().nth(max) else {
        return safe;
    };
    let prefix = &safe[..end];
    let mut bytes = [0; 4];
    let single: &str = next.encode_utf8(&mut bytes);
    if !next.is_ascii() && display_safe(single, 1) != single {
        prefix
            .chars()
            .next_back()
            .map_or("", |base| &prefix[..end - base.len_utf8()])
    } else {
        prefix
    }
}

/// `safe_label` makes an optional label safe to show, or gives `None` when it is blank.
fn safe_label(raw: Option<&str>) -> Option<String> {
    raw.map(|s| a11y_label(s, ""))
        .filter(|s| !s.trim().is_empty())
}

/// `input_detail_desc` describes what an input's nodes leave out: its sequence, sighash type and
/// wallet label. Its outpoint and its address or script are nodes of their own.
pub(super) fn input_detail_desc(inp: &TxInput) -> String {
    let mut parts = vec![format!("sequence {}", inp.sequence)];
    parts.extend(safe_label(inp.sighash_type.as_deref()).map(|sh| format!("sighash {sh}")));
    parts.extend(safe_label(inp.label.as_deref()).map(|l| format!("Wallet label, {l}")));
    parts.join(". ")
}

/// `output_detail_desc` describes what an output's nodes leave out: whether the wallet believes it
/// is change, and its wallet label. It gives `None` when the output has neither.
pub(super) fn output_detail_desc(out: &TxOutput, num: usize) -> Option<String> {
    let change = out
        .is_inferred_change
        .then(|| format!("OpenFROST Wallet believes output {num} is change"));
    let label = safe_label(out.label.as_deref()).map(|l| format!("Wallet label, {l}"));
    let parts: Vec<String> = change.into_iter().chain(label).collect();
    (!parts.is_empty()).then(|| parts.join(". "))
}
