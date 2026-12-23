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
