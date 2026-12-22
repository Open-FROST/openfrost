use super::*;
use crate::{Error, Import, Warning, MAX_BASE64_BYTES, MAX_PSBT_BYTES};
use bitcoin::psbt::raw;
use bitcoin::{Psbt, Sequence};
use ofw_codec::base64;
mod inputs;

fn context<'a>(wallet: &'a WalletDescriptor, coins: &'a [WalletCoin]) -> Import<'a> {
    Import {
        wallet,
        coins,
        lock_time: lock(),
        change_index: Some(12),
    }
}

pub(super) fn check(p: &Psbt) -> crate::Result<crate::Reviewed> {
    context(&wallet(), &coins()).parse(&p.serialize())
}

fn reject(p: &Psbt, error: Error) {
    assert_eq!(check(p).err(), Some(error));
}

#[test]
fn clipboard_and_file_give_the_same_review() {
    let p = proposal();
    let encoded = base64::encode(&p.serialize());
    let found = context(&wallet(), &coins()).parse_base64(&encoded).unwrap();
    assert_eq!(found.psbt(), check(&p).unwrap().psbt());
    let r = found.review();
    assert_eq!(r.recipients.len(), 1);
    assert_eq!(r.recipients[0].vout, 0);
    assert_eq!(r.recipients[0].output, p.unsigned_tx.output[0]);
    let change = r.change.as_ref().unwrap();
    assert_eq!(change.index, 12);
    assert_eq!(change.payment.vout, 1);
    assert_eq!(change.payment.output, p.unsigned_tx.output[1]);
    assert_eq!(r.fee, selection().fee);
    assert_eq!(r.vbytes, selection().weight.div_ceil(4));
    assert_eq!(r.fee_rate_sat_per_kvb, r.fee * 1000 / r.vbytes);
    assert_eq!(r.owned_inputs, [0, 1]);
    assert!(r.warnings.is_empty());
}

#[test]
fn reject_oversize_before_format_and_decode_at_the_cap() {
    let d = wallet();
    let c = coins();
    let reader = context(&d, &c);
    assert_eq!(
        reader.parse(&vec![0; MAX_PSBT_BYTES + 1]).err(),
        Some(Error::TooLarge)
    );
    assert_eq!(
        reader.parse_base64(&"!".repeat(MAX_BASE64_BYTES + 1)).err(),
        Some(Error::TooLarge)
    );
    assert_eq!(
        reader.parse(&vec![0; MAX_PSBT_BYTES]).err(),
        Some(Error::Encoding)
    );
    assert_eq!(
        reader
            .parse_base64(&base64::encode(&vec![0; MAX_PSBT_BYTES + 1]))
            .err(),
        Some(Error::TooLarge)
    );
    assert_eq!(
        reader
            .parse_base64(&base64::encode(&vec![0; MAX_PSBT_BYTES]))
            .err(),
        Some(Error::Encoding)
    );
}

#[test]
fn reject_noncanonical_base64() {
    let d = wallet();
    let c = coins();
    let reader = context(&d, &c);
    for text in ["#", "AB==", "cHNidP8=\n"] {
        assert_eq!(reader.parse_base64(text).err(), Some(Error::Base64));
    }
}

#[test]
fn no_truncation_trailing_maps_bad_keys_or_other_versions() {
    let d = wallet();
    let c = coins();
    let reader = context(&d, &c);
    let mut data = proposal().serialize();
    data.pop();
    assert_eq!(reader.parse(&data).err(), Some(Error::Encoding));
    data.extend([0, 0]);
    assert_eq!(reader.parse(&data).err(), Some(Error::Encoding));
    let mut p = proposal();
    p.version = 2;
    reject(&p, Error::Encoding);
    let mut p = proposal();
    p.unknown.insert(
        raw::Key {
            type_value: 0xfd,
            key: vec![0, 0],
        },
        vec![],
    );
    reject(&p, Error::Encoding);
    let mut p = proposal();
    p.unsigned_tx.input[0].script_sig = payee();
    reject(&p, Error::Encoding);
}

#[test]
fn psbt_v2_only_fields_and_wrong_network_xpubs_fail() {
    let mut p = proposal();
    let key = |tag| raw::Key {
        type_value: tag,
        key: vec![],
    };
    p.unknown.insert(key(2), vec![0; 4]);
    reject(&p, Error::Encoding);
    p.unknown.clear();
    p.inputs[0].unknown.insert(key(0x0e), vec![0; 32]);
    reject(&p, Error::Encoding);
    p.inputs[0].unknown.clear();
    p.outputs[0].unknown.insert(key(3), vec![0; 8]);
    reject(&p, Error::Encoding);
    p.outputs[0].unknown.clear();
    let mut xpub: bitcoin::bip32::Xpub = XPUB.parse().unwrap();
    xpub.network = bitcoin::NetworkKind::Test;
    p.xpub.insert(xpub, account_origin());
    reject(&p, Error::Network);
}

fn unusual() -> Psbt {
    let mut p = proposal();
    p.unsigned_tx.lock_time = LockTime::ZERO;
    p.unsigned_tx.input[1].sequence = Sequence::MAX;
    p.unsigned_tx.version = bitcoin::transaction::Version::ONE;
    let key = raw::Key {
        type_value: 0xaa,
        key: vec![],
    };
    p.unknown.insert(key.clone(), vec![0]);
    p.proprietary.insert(
        raw::ProprietaryKey {
            prefix: b"example".to_vec(),
            subtype: 1,
            key: vec![],
        },
        vec![],
    );
    p.xpub.insert(XPUB.parse().unwrap(), account_origin());
    p.inputs[0].unknown.insert(key.clone(), vec![]);
    p.outputs[1].unknown.insert(key, vec![]);
    p
}

#[test]
fn warnings_show_every_nonstandard_setting_and_extension() {
    let p = unusual();
    let review = check(&p).unwrap();
    let warnings = &review.review().warnings;
    for warning in [
        Warning::LockTime(LockTime::ZERO),
        Warning::Sequence(1, Sequence::MAX),
        Warning::Version(1),
        Warning::ExtraGlobals(3),
        Warning::InputExtensions(0),
        Warning::OutputExtensions(1),
    ] {
        assert!(warnings.contains(&warning));
    }
    assert_eq!(review.psbt(), &p);
}

fn account_origin() -> bitcoin::bip32::KeySource {
    ("73c5da0a".parse().unwrap(), "m/86'/0'/0'".parse().unwrap())
}

#[test]
fn global_xpub_depth_must_match_the_path_in_both_directions() {
    let mut p = proposal();
    let xpub = XPUB.parse().unwrap();
    for path in ["m", "m/86'/0'", "m/86'/0'/0'/0"] {
        p.xpub
            .insert(xpub, (account_origin().0, path.parse().unwrap()));
        reject(&p, Error::Encoding);
        assert_eq!(crate::Export::new(&p).err(), Some(Error::Encoding));
    }
    p.xpub.insert(xpub, account_origin());
    assert_eq!(check(&p).unwrap().psbt(), &p);
}

#[test]
fn bip370_modifiable_flags_end_the_v2_global_range() {
    let key = |type_value| raw::Key {
        type_value,
        key: vec![],
    };
    for tag in 0x02..=0x06 {
        let mut p = proposal();
        p.unknown.insert(key(tag), vec![2]);
        reject(&p, Error::Encoding);
    }
    let mut p = proposal();
    p.unknown.insert(key(0x07), vec![2]);
    assert_eq!(check(&p).unwrap().psbt(), &p);
    assert_eq!(crate::Export::new(&p).unwrap().bytes(), p.serialize());
}
