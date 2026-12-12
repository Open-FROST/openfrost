//! This module defines [`TxModel`], [`TxInput`], [`TxOutput`], [`TxFee`] and exact integer fee
//! calculation for [`super::TxDiagram`].

use ofw_font::display_safe;

use crate::widgets::sats::{
    checked_sum_sats, format_btc_sats, format_fee_rate_tenths, MAX_BTC_SATS,
};

/// This constant caps visual flow boxes and curves per side to bound rendering work.
pub const MAX_VISUAL_FLOW_NODES: usize = 32;
/// This constant caps linear accessibility detail nodes on large transactions.
pub const MAX_A11Y_DETAIL_NODES: usize = 128;
pub(super) const MAX_LABEL_CHARS: usize = 160;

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
    /// At least one input lacked a value or the input list was empty.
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

/// `compute_fee` computes the exact integer fee in satoshis without floating-point arithmetic.
pub fn compute_fee(inputs: &[TxInput], outputs: &[TxOutput]) -> TxFee {
    let Some(out_sum) = checked_sum_sats(outputs.iter().map(|o| o.value_sats)) else {
        return TxFee::Invalid("Output sum exceeds 21,000,000 BTC");
    };
    if inputs.is_empty() {
        return TxFee::Unknown;
    }
    let mut in_sum = 0_u64;
    for inp in inputs {
        let Some(val) = inp.value_sats else {
            return TxFee::Unknown;
        };
        let Some(next) = in_sum.checked_add(val).filter(|&s| s <= MAX_BTC_SATS) else {
            return TxFee::Invalid("Input sum exceeds 21,000,000 BTC");
        };
        in_sum = next;
    }
    match in_sum.checked_sub(out_sum) {
        Some(fee) => TxFee::Known(fee),
        None => TxFee::Invalid("Outputs exceed inputs"),
    }
}

pub(super) fn fee_display_line(fee: TxFee, weight_wu: Option<u64>) -> String {
    match fee {
        TxFee::Known(sats) => {
            let base = format!("Fee {}", format_btc_sats(sats));
            match weight_wu.and_then(|w| format_fee_rate_tenths(sats, w)) {
                Some(rate) => format!("{base} ({rate})"),
                None => base,
            }
        }
        TxFee::Unknown => "Fee unknown".to_string(),
        TxFee::Invalid(reason) => format!("Fee invalid. {reason}"),
    }
}

pub(super) fn input_box_lines(inp: &TxInput) -> (String, String) {
    let title = inp
        .label
        .as_deref()
        .map(|l| display_safe(l, MAX_LABEL_CHARS))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| safe_or(&inp.outpoint, "Input"));
    let amount = match inp.value_sats.filter(|&v| v <= MAX_BTC_SATS) {
        Some(v) => format_btc_sats(v),
        None => "Amount unknown".to_string(),
    };
    (title, amount)
}

pub(super) fn output_box_lines(out: &TxOutput) -> (String, String) {
    let base = out
        .address
        .as_deref()
        .map(|a| display_safe(a, MAX_LABEL_CHARS))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| safe_or(&out.script_hex, "Output script"));
    let title = if out.is_inferred_change {
        format!("Change · {base}")
    } else {
        base
    };
    let amount = if out.value_sats <= MAX_BTC_SATS {
        format_btc_sats(out.value_sats)
    } else {
        "Amount invalid".to_string()
    };
    (title, amount)
}

pub(super) fn tx_meta_line(model: &TxModel) -> String {
    let rbf = if model.rbf_signaled {
        "RBF on"
    } else {
        "RBF off"
    };
    format!("v{} · lock {} · {rbf}", model.version, model.lock_time)
}

const MAX_SCRIPT_CHARS: usize = 512;

pub(super) fn safe_or(raw: &str, fallback: &str) -> String {
    let safe = display_safe(raw, MAX_LABEL_CHARS);
    if safe.trim().is_empty() {
        fallback.to_string()
    } else {
        safe
    }
}

pub(super) fn input_detail_desc(inp: &TxInput) -> String {
    let mut parts = vec![
        safe_or(&inp.outpoint, "Unknown outpoint"),
        display_safe(&inp.address_or_script, MAX_SCRIPT_CHARS),
        format!("sequence {}", inp.sequence),
    ];
    if let Some(lbl) = inp
        .label
        .as_deref()
        .map(|s| display_safe(s, MAX_LABEL_CHARS))
    {
        if !lbl.trim().is_empty() {
            parts.push(format!("Wallet label: {lbl}"));
        }
    }
    parts.join(". ")
}

pub(super) fn output_detail_desc(out: &TxOutput, num: usize) -> String {
    let mut parts = Vec::new();
    if let Some(addr) = out
        .address
        .as_deref()
        .map(|s| display_safe(s, MAX_SCRIPT_CHARS))
    {
        if !addr.trim().is_empty() {
            parts.push(addr);
        }
    }
    if !out.script_hex.trim().is_empty() {
        parts.push(display_safe(&out.script_hex, MAX_SCRIPT_CHARS));
    }
    if out.is_inferred_change {
        parts.push(format!("OpenFROST Wallet believes output {num} is change"));
    }
    if let Some(lbl) = out
        .label
        .as_deref()
        .map(|s| display_safe(s, MAX_LABEL_CHARS))
    {
        if !lbl.trim().is_empty() {
            parts.push(format!("Wallet label: {lbl}"));
        }
    }
    parts.join(". ")
}
