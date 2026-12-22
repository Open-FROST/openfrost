use bitcoin::absolute::LockTime;
use bitcoin::psbt::{Input, Output, Psbt};
use bitcoin::transaction::Version;
use bitcoin::{Amount, ScriptBuf, Sequence, Transaction, TxIn, TxOut};
use ofw_select::{Script, Selection, MAX_STANDARD_TX_WEIGHT};
use ofw_wallet::{KeychainKind, WalletDescriptor};

use crate::keys::Keys;
use crate::{add, fee, inventory, outpoint, signed_weight, Error, Result, WalletCoin};

/// Build a v0 PSBT with recipients in selection order and optional internal change.
///
/// Supply the actual recipient scripts in payment order. The snapshot can also
/// contain unselected coins. When the draft includes change, supply the
/// index of its [`crate::ChangeReservation`]. Review the result with
/// [`crate::Import`] against current history before handing out the draft.
pub fn build(
    descriptor: &WalletDescriptor,
    selection: &Selection,
    coins: &[WalletCoin],
    recipients: &[ScriptBuf],
    change_index: Option<u32>,
    lock_time: LockTime,
) -> Result<Psbt> {
    let keys = Keys::new(descriptor)?;
    let (output, change) = payments(&keys, selection, recipients, change_index)?;
    let input = inputs(selection);
    let tx = Transaction {
        version: Version::TWO,
        lock_time,
        input,
        output,
    };
    let mut psbt = Psbt::from_unsigned_tx(tx).map_err(|_| Error::Transaction)?;
    check_and_fill(&mut psbt, &keys, selection, coins)?;
    if let Some(map) = change {
        *psbt.outputs.last_mut().ok_or(Error::Selection)? = map;
    }
    Ok(psbt)
}

fn inputs(selection: &Selection) -> Vec<TxIn> {
    selection
        .coins
        .iter()
        .map(|coin| TxIn {
            previous_output: outpoint(*coin),
            sequence: Sequence::ENABLE_RBF_NO_LOCKTIME,
            ..TxIn::default()
        })
        .collect()
}

fn check_and_fill(
    psbt: &mut Psbt,
    keys: &Keys,
    selection: &Selection,
    coins: &[WalletCoin],
) -> Result<()> {
    let total = populate(psbt, keys, selection, coins)?;
    if fee(&psbt.unsigned_tx, total)? != selection.fee
        || selection.weight > MAX_STANDARD_TX_WEIGHT
        || signed_weight(&psbt.unsigned_tx) != selection.weight
    {
        return Err(Error::Selection);
    }
    Ok(())
}

fn populate(
    psbt: &mut Psbt,
    keys: &Keys,
    selected: &Selection,
    coins: &[WalletCoin],
) -> Result<u64> {
    let known = inventory(coins)?;
    let mut total = 0;
    for (map, coin) in psbt.inputs.iter_mut().zip(&selected.coins) {
        let entry = known.get(&outpoint(*coin)).ok_or(Error::Selection)?;
        if entry.coin != *coin || coin.frozen {
            return Err(Error::Selection);
        }
        total = add(total, coin.value)?;
        let derived = keys.derive(entry.keychain, entry.index, coin.value)?;
        *map = Input {
            witness_utxo: Some(derived.output),
            tap_internal_key: Some(derived.key),
            tap_key_origins: derived.origins,
            ..Input::default()
        };
    }
    Ok(total)
}

fn payments(
    keys: &Keys,
    s: &Selection,
    recipients: &[ScriptBuf],
    index: Option<u32>,
) -> Result<(Vec<TxOut>, Option<Output>)> {
    if recipients.is_empty() || s.outputs.len() != recipients.len() + usize::from(index.is_some()) {
        return Err(Error::Selection);
    }
    let mut outputs = Vec::new();
    let mut sent = 0;
    for (out, script) in s.outputs.iter().zip(recipients) {
        if out.is_change || class(script) != out.script {
            return Err(Error::Selection);
        }
        sent = add(sent, out.value)?;
        outputs.push(TxOut {
            value: Amount::from_sat(out.value),
            script_pubkey: script.clone(),
        });
    }
    if sent != s.sent {
        return Err(Error::Selection);
    }
    let change = index
        .map(|i| append_change(keys, s, i, &mut outputs))
        .transpose()?;
    Ok((outputs, change))
}

fn class(script: &bitcoin::Script) -> Script {
    let len = script.len() as u64;
    if script.is_witness_program() {
        Script::Witness(len)
    } else {
        Script::Legacy(len)
    }
}

fn append_change(
    keys: &Keys,
    s: &Selection,
    index: u32,
    outputs: &mut Vec<TxOut>,
) -> Result<Output> {
    let change = s
        .outputs
        .last()
        .filter(|o| o.is_change && o.script == Script::P2TR)
        .ok_or(Error::Selection)?;
    let derived = keys.derive(KeychainKind::Internal, index, change.value)?;
    outputs.push(derived.output);
    Ok(Output {
        tap_internal_key: Some(derived.key),
        tap_key_origins: derived.origins,
        ..Output::default()
    })
}
