//! Decide whether to use final data for sizing and extraction. These checks
//! cover the spending structure. Foreign signatures and scripts still need
//! independent validation.

use bitcoin::constants::MAX_SCRIPT_ELEMENT_SIZE;
use bitcoin::psbt::Input;
use bitcoin::secp256k1::{Secp256k1, XOnlyPublicKey};
use bitcoin::taproot::{ControlBlock, Signature};
use bitcoin::{PublicKey, Script, ScriptBuf, TxOut, Witness};

const MAX_SCRIPT_BYTES: usize = 10_000;
const MAX_STACK_ITEMS: usize = 1_000;

pub(crate) fn complete(input: &Input, prev: &TxOut) -> bool {
    let program = &prev.script_pubkey;
    let script = input.final_script_sig.as_deref().filter(|s| !s.is_empty());
    let witness = input
        .final_script_witness
        .as_ref()
        .filter(|w| !w.is_empty());
    if *program == ScriptBuf::new_p2a() {
        return script.is_none() && witness.is_none();
    }
    if program.is_witness_program() {
        return script.is_none() && witness.is_some_and(|w| native(program, w));
    }
    let Some(script) = script else {
        return false;
    };
    if program.is_op_return() || program.len() > MAX_SCRIPT_BYTES || !valid_pushes(script) {
        return false;
    }
    if program.is_p2sh() {
        return wrapped(program, script, witness);
    }
    witness.is_none() && (!program.is_p2pkh() || p2pkh(program, script))
}

fn valid_pushes(script: &Script) -> bool {
    if script.len() > MAX_SCRIPT_BYTES || !script.is_push_only() {
        return false;
    }
    script.instructions().enumerate().all(|(i, ins)| {
        i < MAX_STACK_ITEMS
            && ins.is_ok_and(|op| {
                op.push_bytes()
                    .is_none_or(|bytes| bytes.len() <= MAX_SCRIPT_ELEMENT_SIZE)
            })
    })
}

fn wrapped(program: &Script, script: &Script, witness: Option<&Witness>) -> bool {
    const DIRECT_PUSH_BYTES: usize = 1;
    let Some(redeem) = script.redeem_script() else {
        return false;
    };
    if redeem.to_p2sh() != *program {
        return false;
    }
    if !redeem.is_witness_program() {
        return witness.is_none();
    }
    // A witness program fits in a direct push. Extra pushes and PUSHDATA
    // encodings change the scriptSig and are forbidden by BIP 141.
    script.len() == redeem.len() + DIRECT_PUSH_BYTES
        && (redeem.is_p2wpkh() || redeem.is_p2wsh())
        && witness.is_some_and(|w| native(redeem, w))
}

fn p2pkh(program: &Script, script: &Script) -> bool {
    use bitcoin::script::Instruction::PushBytes;
    let mut pushes = script.instructions();
    matches!((pushes.next(), pushes.next(), pushes.next()),
        (Some(Ok(PushBytes(sig))), Some(Ok(PushBytes(key))), None)
            if key_pair(program, sig.as_bytes(), key.as_bytes()))
}

fn key_pair(program: &Script, sig: &[u8], key: &[u8]) -> bool {
    let Ok(pk) = PublicKey::from_slice(key) else {
        return false;
    };
    bitcoin::ecdsa::Signature::from_slice(sig).is_ok()
        && ScriptBuf::new_p2pkh(&pk.pubkey_hash()) == *program
}

fn native(program: &Script, witness: &Witness) -> bool {
    if let Some(script) = program.p2wpkh_script_code() {
        let mut items = witness.iter();
        return matches!((items.next(), items.next(), items.next()),
            (Some(sig), Some(key), None) if key_pair(&script, sig, key));
    }
    if program.is_p2wsh() {
        return witness.witness_script().is_some_and(|script| {
            script.len() <= MAX_SCRIPT_BYTES
                && script.to_p2wsh() == *program
                && stack(witness, witness.len() - 1)
        });
    }
    program.is_p2tr() && taproot(program, witness)
}

fn stack(witness: &Witness, items: usize) -> bool {
    items <= MAX_STACK_ITEMS
        && witness
            .iter()
            .take(items)
            .all(|item| item.len() <= MAX_SCRIPT_ELEMENT_SIZE)
}

fn taproot(program: &Script, witness: &Witness) -> bool {
    const VERSION_AND_PUSH: usize = 2;
    const SCRIPT_AND_PROOF: usize = 2;
    let Some(key) = program
        .as_bytes()
        .get(VERSION_AND_PUSH..)
        .and_then(|k| XOnlyPublicKey::from_slice(k).ok())
    else {
        return false;
    };
    let Some(proof) = witness.taproot_control_block() else {
        return witness.nth(0).is_some_and(|sig| {
            Signature::from_slice(sig).is_ok()
                && (sig.len() == crate::SIGNATURE_BYTES || sig.last() != Some(&0))
        });
    };
    let (Ok(block), Some(leaf)) = (ControlBlock::decode(proof), witness.taproot_leaf_script())
    else {
        return false;
    };
    let annex = usize::from(witness.taproot_annex().is_some());
    stack(witness, witness.len() - SCRIPT_AND_PROOF - annex)
        && block.verify_taproot_commitment(&Secp256k1::verification_only(), key, leaf.script)
}
