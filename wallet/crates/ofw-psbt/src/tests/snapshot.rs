use super::outside::outside;
use super::*;
use crate::Error;
use bitcoin::Psbt;
use ofw_wallet::{
    DerivationState,
    KeychainKind::{External, Internal},
    DEFAULT_GAP_LIMIT,
};

fn payment(script: ScriptBuf) -> Psbt {
    let mut p = proposal();
    p.outputs.pop();
    p.unsigned_tx.output.pop();
    p.unsigned_tx.output[0].script_pubkey = script;
    p
}

fn refuse_all(data: &mut Fixture, coins: &[WalletCoin], p: &Psbt, error: Error) {
    let bytes = p.serialize();
    let tx = &p.unsigned_tx;
    let results = [
        data.reader(coins).parse(&bytes).err(),
        data.reader(coins).check_outputs(tx).err(),
        outside(data, coins).parse(&bytes).err(),
        outside(data, coins).check_outputs(tx).err(),
    ];
    assert_eq!(results, [Some(error); 4]);
    assert!(data.history.reserved_receives.is_empty());
    assert_eq!(data.history.reserved_change, None);
}

fn accept_all(data: &mut Fixture, coins: &[WalletCoin], p: &Psbt) {
    let bytes = p.serialize();
    let tx = &p.unsigned_tx;
    let results = [
        data.reader(coins).parse(&bytes).err(),
        data.reader(coins).check_outputs(tx).err(),
        outside(data, coins).parse(&bytes).err(),
        outside(data, coins).check_outputs(tx).err(),
    ];
    assert_eq!(results, [None; 4]);
}

fn blank(wallet: DerivationState) -> Fixture {
    Fixture {
        wallet,
        history: crate::AddressHistory::default(),
        change: None,
    }
}

#[test]
fn lookahead_clamps_at_the_derivation_cap_across_all_review_paths() {
    let cap = ofw_wallet::MAX_DERIVED_PER_KEYCHAIN;
    let mut short = fixture(&wallet(), None);
    let gap = short.wallet.gap_limit();
    short.wallet.mark_used(External, cap - gap - 2).unwrap();
    assert_eq!(short.wallet.derived_count(External), cap - 1);
    let p = payment(payee());
    let through = cap - 1;
    let err = Error::DeriveFurther {
        keychain: External,
        through,
    };
    for highest in [cap - gap - 1, cap - gap, cap - 1] {
        let snapshot = [coins()[0], coins()[1], deposit(highest)];
        let mut full = blank(short.wallet.clone());
        full.wallet.mark_used(External, highest).unwrap();
        assert_eq!(full.wallet.derived_count(External), cap);
        accept_all(&mut full, &snapshot, &p);
        let mut lagging = blank(short.wallet.clone());
        refuse_all(&mut lagging, &snapshot, &p, err);
        lagging.wallet.mark_used(External, through).unwrap();
        accept_all(&mut lagging, &snapshot, &p);
    }
}

#[test]
fn snapshot_coin_past_the_cursor_widens_the_required_cache() {
    let mut data = fixture(&wallet(), None);
    let snapshot = coins();
    data.wallet = DerivationState::new(wallet(), DEFAULT_GAP_LIMIT).unwrap();
    data.wallet.mark_used(Internal, snapshot[1].index).unwrap();
    let p = payment(data.wallet.script_at(External, 20).unwrap());
    let error = Error::DeriveFurther {
        keychain: External,
        through: 24,
    };
    assert_eq!(data.wallet.derived_count(External), 20);
    refuse_all(&mut data, &snapshot, &p, error);
    assert_eq!(data.wallet.derived_count(External), 20);
    data.wallet
        .mark_used(External, snapshot[0].index - 1)
        .unwrap();
    assert_eq!(data.wallet.derived_count(External), 24);
    refuse_all(&mut data, &snapshot, &p, error);
    data.wallet.mark_used(External, snapshot[0].index).unwrap();
    assert_eq!(data.wallet.derived_count(External), 25);
    let reader = data.reader(&snapshot);
    let expected = Some(Error::ReusedAddress(0));
    assert_eq!(reader.parse(&p.serialize()).err(), expected);
    assert_eq!(reader.check_outputs(&p.unsigned_tx).err(), expected);
}

#[test]
fn staging_cannot_fill_a_missing_change_gap() {
    let mut data = fixture(&wallet(), None);
    let snapshot = coins();
    data.wallet = DerivationState::new(wallet(), DEFAULT_GAP_LIMIT).unwrap();
    data.wallet.mark_used(External, snapshot[0].index).unwrap();
    let error = Error::DeriveFurther {
        keychain: Internal,
        through: 28,
    };
    refuse_all(&mut data, &snapshot, &proposal(), error);
    assert_eq!(data.wallet.highest_revealed(Internal), None);
}

const RECEIVE: u32 = 5;
const CHANGE: u32 = 12;
const SIGNER: u8 = 1;

fn deposit(index: u32) -> WalletCoin {
    let mut coin = coins()[0];
    coin.coin.outpoint.vout += 1;
    coin.coin.frozen = true;
    coin.index = index;
    coin
}

fn refuse_recheck(data: &Fixture, snapshot: &[WalletCoin], p: &Psbt, error: Error) {
    let reader = data.reader(snapshot);
    let psbt = reader.parse(&p.serialize()).err();
    let raw = reader.check_outputs(&p.unsigned_tx).err();
    assert_eq!([psbt, raw], [Some(error); 2]);
}

#[test]
fn snapshot_coin_of_another_transaction_retires_its_address() {
    let mut data = fixture(&wallet(), None);
    let p = payment(data.reserve_receive());
    let mut snapshot = coins().to_vec();
    snapshot.push(deposit(RECEIVE));
    refuse_recheck(&data, &snapshot, &p, Error::RetiredAddress(0));
}

#[test]
fn first_import_reports_retirement_before_reuse_of_an_issued_index() {
    let mut data = fixture(&wallet(), None);
    let (index, _, script) = data.wallet.reveal_next(External).unwrap();
    let p = payment(script);
    let mut snapshot = coins().to_vec();
    snapshot.push(deposit(index));
    refuse_all(&mut data, &snapshot, &p, Error::RetiredAddress(0));
    assert_eq!(data.wallet.highest_revealed(External), Some(index));
}

pub(super) fn observed() -> (Fixture, crate::Reviewed, Vec<WalletCoin>) {
    use bitcoin::hashes::Hash;
    let mut data = fixture(&finalize::signing_wallet(SIGNER), Some(CHANGE));
    let mut p = finalize::packet(SIGNER);
    p.unsigned_tx.output[0].script_pubkey = data.reserve_receive();
    assert!(data.history.reserved_receives.contains(&RECEIVE));
    let mut snapshot = coins().to_vec();
    let reviewed = data.reader(&snapshot).parse(&p.serialize()).unwrap();
    let tx = &p.unsigned_tx;
    let txid = tx.compute_txid().to_byte_array();
    data.history.common_inputs = Some([tx.input[0].previous_output].into());
    for (vout, keychain, index) in [(0, External, RECEIVE), (1, Internal, CHANGE)] {
        data.wallet.mark_used(keychain, index).unwrap();
        snapshot.push(WalletCoin {
            coin: Coin {
                outpoint: OutPoint { txid, vout },
                value: tx.output[vout as usize].value.to_sat(),
                confirmed: false,
                frozen: false,
            },
            keychain,
            index,
        });
    }
    (data, reviewed, snapshot)
}

#[test]
fn recheck_of_the_same_transaction_keeps_its_own_reserved_outputs() {
    let (data, reviewed, snapshot) = observed();
    let signatures = [0, 1].map(|vin| finalize::sign(&reviewed, SIGNER, vin, true));
    let done = ready(reviewed.finalize(&signatures).unwrap());
    let reader = data.reader(&snapshot);
    let raw = reader.check_outputs(done.transaction().transaction()).err();
    let psbt = reader.parse(&reviewed.psbt().serialize()).err();
    assert_eq!([raw, psbt], [None, None]);
}

#[test]
fn own_output_exemption_needs_the_active_reservation() {
    let (mut data, reviewed, snapshot) = observed();
    data.history.reserved_receives.clear();
    refuse_recheck(&data, &snapshot, reviewed.psbt(), Error::ReusedAddress(0));
}

#[test]
fn own_output_exemption_needs_a_verified_common_input() {
    let (mut data, reviewed, snapshot) = observed();
    data.history.common_inputs = Some([bitcoin::OutPoint::null()].into());
    refuse_recheck(&data, &snapshot, reviewed.psbt(), Error::Change);
    data.wallet.mark_used(External, RECEIVE + 1).unwrap();
    data.wallet.mark_used(Internal, CHANGE + 1).unwrap();
    data.history.common_inputs = None;
    refuse_recheck(&data, &snapshot, reviewed.psbt(), Error::RetiredAddress(0));
}

#[test]
fn own_output_exemption_does_not_cover_a_second_transaction_to_that_address() {
    let (data, reviewed, snapshot) = observed();
    let mut second = reviewed.psbt().clone();
    second.unsigned_tx.lock_time = LockTime::ZERO;
    refuse_recheck(&data, &snapshot, &second, Error::RetiredAddress(0));
}

#[test]
fn another_coin_at_the_same_address_still_retires_it_on_recheck() {
    let (data, reviewed, mut snapshot) = observed();
    snapshot.push(deposit(RECEIVE));
    refuse_recheck(&data, &snapshot, reviewed.psbt(), Error::RetiredAddress(0));
}
