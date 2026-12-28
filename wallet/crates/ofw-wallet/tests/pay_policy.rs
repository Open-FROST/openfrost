//! Payment checks apply to BIP-21 requests even for addresses the wallet can decode.

#![forbid(unsafe_code)]

use bitcoin::absolute::LockTime;
use bitcoin::consensus::serialize;
use bitcoin::hashes::Hash;
use bitcoin::transaction::Version;
use bitcoin::{
    Address, Amount, OutPoint, PubkeyHash, ScriptBuf, ScriptHash, Transaction, TxIn, TxOut, Txid,
    WitnessProgram, WitnessVersion,
};
use ofw_wallet::ofw_script_policy::{check_output, OutputForm};
use ofw_wallet::PayRefusal::{NoSpendingRules, NotActiveYet, Unsupported};
use ofw_wallet::{
    check_payable, refuse_unsafe_outputs, verify_raw_tx, AddressOwnership, Bip21Uri, Bip329Type,
    DerivationState, LabelStore, PayRefusal, WalletDescriptor, WalletError, WalletNetwork,
    DEFAULT_GAP_LIMIT,
};

const MAIN: WalletNetwork = WalletNetwork::Main;
const NOT_ACTIVE: &str = "This address type isn't active on Bitcoin yet. Anyone could take this payment. Ask for another address.";
const NO_RULES: &str = "Bitcoin has no spending rules for this address type. Anyone could take this payment. Ask for another address.";
const ANCHOR: [u8; 2] = [0x4e, 0x73];
const NETWORKS: [WalletNetwork; 3] = [MAIN, WalletNetwork::Signet, WalletNetwork::Regtest];
const ACCOUNT_XPUB: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
const SAMPLE_WIF: &str = "5HueCGU8rMjxEXxiPuD5BDku4MkFqeZyd4dZ1jvhTVqvbTLvyTJ";

fn address(net: WalletNetwork, version: u8, bytes: &[u8]) -> Address {
    let version = WitnessVersion::try_from(version).unwrap();
    let program = WitnessProgram::new(version, bytes).unwrap();
    Address::from_witness_program(program, net.to_bitcoin_network())
}

fn refused(net: WalletNetwork, dest: Address, reason: PayRefusal, text: &str) {
    let bare = format!("bitcoin:{dest}");
    let amount = format!("{bare}?amount=0.01");
    for result in [
        Bip21Uri::parse(&bare, net),
        Bip21Uri::parse(&amount, net),
        Bip21Uri::parse(&bare.to_ascii_uppercase(), net),
        Bip21Uri::new(net, dest, None, None, None),
    ] {
        let err = result.unwrap_err();
        assert_eq!(err, WalletError::PaymentRefused(reason));
        assert_eq!(err.to_string(), text);
    }
}

#[test]
fn both_payment_paths_refuse_inactive_v2() {
    for net in NETWORKS {
        refused(net, address(net, 2, &[1; 32]), NotActiveYet, NOT_ACTIVE);
    }
}

#[test]
fn both_payment_paths_refuse_the_anchor_and_other_unassigned_programs() {
    for net in NETWORKS {
        refused(net, address(net, 1, &ANCHOR), NoSpendingRules, NO_RULES);
        for len in [20, 31, 33, 40] {
            refused(
                net,
                address(net, 1, &vec![1; len]),
                NoSpendingRules,
                NO_RULES,
            );
        }
        for len in [2, 20, 40] {
            refused(
                net,
                address(net, 2, &vec![1; len]),
                NoSpendingRules,
                NO_RULES,
            );
        }
        for version in 3..=16 {
            refused(
                net,
                address(net, version, &[1; 32]),
                NoSpendingRules,
                NO_RULES,
            );
        }
    }
}

#[test]
fn accepts_all_five_address_forms() {
    for net in NETWORKS {
        let btc = net.to_bitcoin_network();
        for dest in [
            Address::p2pkh(PubkeyHash::from_byte_array([1; 20]), btc),
            Address::p2sh_from_hash(ScriptHash::from_byte_array([1; 20]), btc),
            address(net, 0, &[1; 20]),
            address(net, 0, &[1; 32]),
            address(net, 1, &[1; 32]),
        ] {
            let parsed = Bip21Uri::parse(&format!("bitcoin:{dest}"), net).unwrap();
            assert_eq!(parsed.address(), &dest);
            assert_eq!(Bip21Uri::new(net, dest, None, None, None), Ok(parsed));
        }
    }
}

#[test]
fn secret_and_network_checks_come_first() {
    let dest = address(MAIN, 2, &[1; 32]);
    let secret = format!("bitcoin:{dest}?label={SAMPLE_WIF}");
    assert_eq!(
        Bip21Uri::parse(&secret, MAIN),
        Err(WalletError::PrivateKeyRefused)
    );
    let other = WalletNetwork::Signet;
    assert_eq!(
        Bip21Uri::parse(&format!("bitcoin:{dest}"), other),
        Err(WalletError::WrongNetwork)
    );
    assert_eq!(
        Bip21Uri::new(other, dest, None, None, None),
        Err(WalletError::WrongNetwork)
    );
}

fn derivation(kind: &str) -> DerivationState {
    let text = format!("{kind}({ACCOUNT_XPUB}/<0;1>/*)");
    let descriptor = WalletDescriptor::parse(&text, MAIN).unwrap();
    DerivationState::new(descriptor, DEFAULT_GAP_LIMIT).unwrap()
}

#[test]
fn ownership_and_labels_still_read_v2_addresses() {
    let addr = address(MAIN, 2, &[1; 32]).to_string();
    assert!(addr.starts_with("bc1z"));
    assert_eq!(
        derivation("tr").check_address(&addr, 0),
        Ok(AddressOwnership::NotOwned)
    );
    let mut labels = LabelStore::new(MAIN);
    let record = format!(r#"{{"type":"addr","ref":"{addr}","label":"old"}}"#);
    assert_eq!(labels.import_jsonl(&record), Ok(1));
    assert_eq!(labels.label_for(Bip329Type::Addr, &addr, None), Some("old"));
}

#[test]
fn derived_receive_and_change_scripts_are_payable() {
    for (kind, form) in [
        ("tr", OutputForm::V1Taproot),
        ("wpkh", OutputForm::V0KeyHash),
    ] {
        let state = derivation(kind);
        let scripts = state.all_derived_scripts();
        assert!(!scripts.is_empty());
        for script in scripts.values() {
            assert_eq!(check_output(script.as_bytes()), Ok(form));
            assert_eq!(check_payable(script), Ok(()));
        }
    }
}

fn output(version: u8) -> TxOut {
    TxOut {
        value: Amount::from_sat(1000),
        script_pubkey: address(MAIN, version, &[1; 32]).script_pubkey(),
    }
}

fn payment() -> Transaction {
    Transaction {
        version: Version::TWO,
        lock_time: LockTime::ZERO,
        input: vec![TxIn {
            previous_output: OutPoint::new(Txid::from_byte_array([1; 32]), 0),
            ..TxIn::default()
        }],
        output: vec![output(1), output(2), output(1)],
    }
}

#[test]
fn history_accepts_a_transaction_whose_second_output_is_refused() {
    let mut tx = payment();
    let history = verify_raw_tx(&serialize(&tx), None).unwrap();
    assert_eq!(
        refuse_unsafe_outputs(history.transaction()),
        Err((1, NotActiveYet))
    );
    tx.output.remove(1);
    assert_eq!(refuse_unsafe_outputs(&tx), Ok(()));
}

#[test]
fn the_first_refusal_wins_even_at_zero_value() {
    let mut tx = payment();
    let script = ScriptBuf::from_bytes(vec![0x6a]);
    assert_eq!(
        check_payable(&script),
        Err(WalletError::PaymentRefused(Unsupported))
    );
    tx.output.insert(
        0,
        TxOut {
            value: Amount::ZERO,
            script_pubkey: script,
        },
    );
    assert_eq!(refuse_unsafe_outputs(&tx), Err((0, Unsupported)));
}
