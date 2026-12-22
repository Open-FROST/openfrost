use super::finalize::{packet, sign, signing_wallet, verify};
use super::*;
use crate::{Error, Export, Import, MAX_PSBT_BYTES};
use bitcoin::Psbt;
use ofw_qr::ur::{Received, UrDecoder, UrEncodeError, UrType, MAX_PAYLOAD_LEN};

fn scan(export: &Export) -> Vec<u8> {
    let mut decoder = UrDecoder::new();
    let mut encoder = export.qr(80).unwrap();
    assert!(encoder.fragment_count() > 1);
    for _ in 0..encoder.fragment_count() {
        let part = encoder.next_part();
        assert!(part.starts_with("UR:PSBT/"));
        if let Received::Complete(found) = decoder.receive(part.as_bytes()).unwrap() {
            assert_eq!(found.ur_type, UrType::Psbt);
            return found.payload;
        }
    }
    panic!("missing payload after one complete pass");
}

#[test]
fn build_export_import_sign_finalize_extract_and_verify_each_transport() {
    let p = packet(1);
    let export = Export::new(&p).unwrap();
    let descriptor = signing_wallet(1);
    let snapshot = coins();
    let reader = Import {
        wallet: &descriptor,
        coins: &snapshot,
        lock_time: lock(),
        change_index: Some(12),
    };
    let qr = scan(&export);
    assert_eq!(qr, export.bytes());
    let file = reader.parse(export.bytes()).unwrap();
    let text = reader.parse_base64(&export.base64()).unwrap();
    let camera = reader.parse(&qr).unwrap();
    for reviewed in [file, text, camera] {
        assert_eq!(reviewed.psbt(), &p);
        finish(&reviewed, &reader);
    }
}

fn finish(reviewed: &crate::Reviewed, reader: &Import<'_>) {
    let signatures = [sign(reviewed, 1, 0, true), sign(reviewed, 1, 1, true)];
    let done = ready(reviewed.finalize(&signatures).unwrap());
    let exported = Export::new(done.psbt()).unwrap();
    let finalized = Psbt::deserialize(exported.bytes()).unwrap();
    assert_eq!(&finalized, done.psbt());
    let tx = finalized.extract_tx().unwrap();
    assert_eq!(&tx, done.transaction().transaction());
    verify(&tx, reviewed);
    assert_eq!(
        reader.parse(exported.bytes()).err(),
        Some(Error::FinalizedInput(0))
    );
}

fn padded(size: usize) -> Psbt {
    let mut p = proposal();
    let key = bitcoin::psbt::raw::Key {
        type_value: 0x55,
        key: vec![],
    };
    p.unknown.insert(key.clone(), vec![0; size]);
    let excess = p.serialize().len() - size;
    p.unknown.get_mut(&key).unwrap().truncate(size - excess);
    // Crossing a CompactSize boundary shortens the length prefix itself.
    let remaining = size - p.serialize().len();
    p.unknown.get_mut(&key).unwrap().extend(vec![0; remaining]);
    assert_eq!(p.serialize().len(), size);
    p
}

#[test]
fn file_and_clipboard_caps_are_independent_of_qr_capacity() {
    let p = padded(MAX_PSBT_BYTES);
    let export = Export::new(&p).unwrap();
    let reader = Import {
        wallet: &wallet(),
        coins: &coins(),
        lock_time: lock(),
        change_index: Some(12),
    };
    assert_eq!(reader.parse_base64(&export.base64()).unwrap().psbt(), &p);
    assert_eq!(export.qr(200).err(), Some(UrEncodeError::TooLarge));
    assert_eq!(
        Export::new(&padded(MAX_PSBT_BYTES + 1)).err(),
        Some(Error::TooLarge)
    );
}

#[test]
fn use_qr_limits_and_report_fragment_errors() {
    let export = Export::new(&padded(MAX_PAYLOAD_LEN)).unwrap();
    assert!(export.qr(200).is_ok());
    assert_eq!(export.qr(0).err(), Some(UrEncodeError::FragmentTooShort));
    let export = Export::new(&padded(MAX_PAYLOAD_LEN + 1)).unwrap();
    assert_eq!(export.qr(200).err(), Some(UrEncodeError::TooLarge));
}

#[test]
fn stop_before_export_if_the_maps_or_version_are_inconsistent() {
    let mut p = proposal();
    p.version = 2;
    assert_eq!(Export::new(&p).err(), Some(Error::Encoding));
    p.version = 0;
    p.inputs.pop();
    assert_eq!(Export::new(&p).err(), Some(Error::Encoding));
    let mut p = proposal();
    p.outputs.push(Default::default());
    assert_eq!(Export::new(&p).err(), Some(Error::Encoding));
}

fn two_recipients() -> [Recipient; 2] {
    let first = Recipient {
        script: ofw_select::Script::Witness(22),
        value: 12_000,
    };
    let second = Recipient {
        script: ofw_select::Script::Legacy(25),
        value: 7_750,
    };
    [first, second]
}

#[test]
fn multiple_payments_keep_their_values_and_order_without_change() {
    let [first, second] = two_recipients();
    let legacy =
        bitcoin::ScriptBuf::new_p2pkh(&"abababababababababababababababababababab".parse().unwrap());
    let scripts = [payee(), legacy];
    let rate = FeeRate::from_sat_per_kvb(1000).unwrap();
    let s = manual(&coins().map(|c| c.coin), &[first, second], rate).unwrap();
    assert_eq!(s.change(), None);
    let p = crate::build(&signing_wallet(1), &s, &coins(), &scripts, None, lock()).unwrap();
    let export = Export::new(&p).unwrap();
    let reader = Import {
        wallet: &signing_wallet(1),
        coins: &coins(),
        lock_time: lock(),
        change_index: None,
    };
    let r = reader.parse(export.bytes()).unwrap();
    assert!(r.review().change.is_none());
    assert_eq!(r.review().recipients.len(), 2);
    for (payment, script) in r.review().recipients.iter().zip(scripts) {
        assert_eq!(payment.output.script_pubkey, script);
    }
    assert_eq!(r.review().recipients[0].output.value.to_sat(), first.value);
    assert_eq!(r.review().recipients[1].output.value.to_sat(), second.value);
    finish(&r, &reader);
}

#[test]
fn fixed_keys_and_master_xpubs_export_their_actual_origins() {
    use bitcoin::bip32::{Xpriv, Xpub};
    use bitcoin::secp256k1::Secp256k1;
    let master = Xpriv::new_master(bitcoin::NetworkKind::Main, &[7; 32]).unwrap();
    let xpub = Xpub::from_priv(&Secp256k1::new(), &master);
    let fp = xpub.fingerprint();
    for (body, path) in [
        (format!("tr({xpub}/*)"), "m/0"),
        (format!("tr([{fp}]{})", xpub.to_x_only_pub()), "m"),
        (format!("tr([{fp}]{})", xpub.public_key), "m"),
    ] {
        let d = descriptor(&body);
        let reviewed = single_input(&d);
        let map = &reviewed.psbt().inputs[0];
        let origin = &map.tap_key_origins[&map.tap_internal_key.unwrap()].1;
        assert_eq!(origin, &(fp, path.parse().unwrap()));
    }
}

fn single_input(wallet: &WalletDescriptor) -> crate::Reviewed {
    let mut picked = coins()[0];
    picked.index = 0;
    let recipient = Recipient {
        value: 9800,
        script: ofw_select::Script::Witness(22),
    };
    let rate = FeeRate::from_sat_per_kvb(1000).unwrap();
    let s = manual(&[picked.coin], &[recipient], rate).unwrap();
    let packet = crate::build(wallet, &s, &[picked], &[payee()], None, lock()).unwrap();
    let reader = Import {
        wallet,
        coins: &[picked],
        lock_time: lock(),
        change_index: None,
    };
    reader.parse(Export::new(&packet).unwrap().bytes()).unwrap()
}

#[test]
fn fixed_and_account_keys_without_origins_can_send() {
    let xpub: bitcoin::bip32::Xpub = XPUB.parse().unwrap();
    for body in [
        format!("tr({})", xpub.to_x_only_pub()),
        format!("tr({})", xpub.public_key),
        format!("tr({xpub}/0/*)"),
    ] {
        let reviewed = single_input(&descriptor(&body));
        let input = &reviewed.psbt().inputs[0];
        assert!(input.tap_internal_key.is_some());
        assert!(input.tap_key_origins.is_empty());
        assert_eq!(reviewed.review().owned_inputs, [0]);
    }
}

#[test]
fn originless_account_change_needs_a_pin_to_leave_the_payments() {
    let d = descriptor(&format!("tr({XPUB}/<0;1>/*)"));
    let p = crate::build(&d, &selection(), &coins(), &[payee()], Some(12), lock()).unwrap();
    let mut reader = Import {
        wallet: &d,
        coins: &coins(),
        lock_time: lock(),
        change_index: Some(12),
    };
    assert!(p.outputs[1].tap_key_origins.is_empty());
    let bytes = Export::new(&p).unwrap();
    let reviewed = reader.parse(bytes.bytes()).unwrap();
    assert_eq!(reviewed.review().change.as_ref().unwrap().index, 12);
    assert_eq!(reviewed.review().owned_inputs, [0, 1]);
    reader.change_index = None;
    assert_eq!(
        reader
            .parse(bytes.bytes())
            .unwrap()
            .review()
            .recipients
            .len(),
        2
    );
}

#[test]
fn sending_from_a_fixed_key_needs_no_invented_fingerprint() {
    use bitcoin::key::TapTweak;
    use bitcoin::secp256k1::{Message, Secp256k1};
    use bitcoin::sighash::{Prevouts, SighashCache};
    let secp = Secp256k1::new();
    let master = bitcoin::bip32::Xpriv::new_master(bitcoin::NetworkKind::Main, &[3; 32]).unwrap();
    let pair = master.to_keypair(&secp);
    let d = descriptor(&format!("tr({})", pair.x_only_public_key().0));
    let r = single_input(&d);
    let digest = SighashCache::new(&r.psbt().unsigned_tx)
        .taproot_key_spend_signature_hash(
            0,
            &Prevouts::All(r.prevouts()),
            bitcoin::TapSighashType::Default,
        )
        .unwrap();
    let tweaked = pair.tap_tweak(&secp, None).to_keypair();
    let sig = secp.sign_schnorr_no_aux_rand(&Message::from(digest), &tweaked);
    let done = ready(r.finalize(&[sig.serialize()]).unwrap());
    verify(done.transaction().transaction(), &r);
}

#[test]
fn every_transport_strips_global_xpubs_and_keeps_other_maps_intact() {
    let mut p = proposal();
    assert!(p.xpub.is_empty());
    let key = bitcoin::psbt::raw::Key {
        type_value: 0xaa,
        key: vec![7],
    };
    p.unknown.insert(key, vec![1]);
    let expected = p.serialize();
    let origin = ("73c5da0a".parse().unwrap(), "m/86'/0'/0'".parse().unwrap());
    let account: bitcoin::bip32::Xpub = XPUB.parse().unwrap();
    p.xpub.insert(account, origin);
    let master = bitcoin::bip32::Xpriv::new_master(account.network, &[8; 32]).unwrap();
    let root = bitcoin::bip32::Xpub::from_priv(&bitcoin::secp256k1::Secp256k1::new(), &master);
    p.xpub
        .insert(root, (root.fingerprint(), Default::default()));
    let reviewed = super::import::check(&p).unwrap();
    let export = Export::new(reviewed.psbt()).unwrap();
    assert_eq!(export.bytes(), expected);
    assert_eq!(export.base64(), ofw_codec::base64::encode(&expected));
    assert_eq!(scan(&export), expected);
    assert_eq!(reviewed.psbt(), &p);
}
