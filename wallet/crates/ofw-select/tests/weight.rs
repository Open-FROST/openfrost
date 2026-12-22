use ofw_select::{
    output_weight, transaction_weight, Coin, Error, FeeRate, OutPoint, Recipient, Script,
    KEY_PATH_INPUT_WEIGHT, MAX_MONEY, P2TR_OUTPUT_WEIGHT, TX_OVERHEAD_WEIGHT,
};

fn taproot() -> Recipient {
    Recipient {
        script: Script::P2TR,
        value: 1_000,
    }
}

#[test]
fn coin_carries_identity_value_and_independent_spend_flags() {
    let coin = Coin {
        outpoint: OutPoint {
            txid: [8; 32],
            vout: 3,
        },
        value: MAX_MONEY,
        frozen: true,
        confirmed: false,
    };
    assert_eq!(coin.outpoint.vout, 3);
    assert!(coin.frozen && !coin.confirmed);
}

#[test]
fn hand_count_a_default_sighash_key_path_spend_and_round_up_twice() {
    // Stripped bytes = 10 + 41 + 43 + 43. Witness = marker and flag + 66 bytes.
    assert_eq!(TX_OVERHEAD_WEIGHT, 42);
    assert_eq!(KEY_PATH_INPUT_WEIGHT, 230);
    assert_eq!(P2TR_OUTPUT_WEIGHT, 172);
    let wu = transaction_weight(1, &[taproot()], true).unwrap();
    assert_eq!(wu, 616);
    let rate = FeeRate::from_sat_per_kvb(1_501).unwrap();
    assert_eq!(rate.sat_per_kvb(), 1_501);
    assert_eq!(rate.fee_for_weight(wu), Ok(232));
    // Two inputs, one output. 674 WU rounds to 169 vB, then 253.669 sat to 254.
    let wu = transaction_weight(2, &[taproot()], false).unwrap();
    assert_eq!(wu, 674);
    assert_eq!(rate.fee_for_weight(wu), Ok(254));
}

#[test]
fn compact_size_expands_for_scripts_input_counts_and_change() {
    for (len, width) in [
        (22, 1),
        (25, 1),
        (252, 1),
        (253, 3),
        (65_535, 3),
        (65_536, 5),
        (4_294_967_295, 5),
        (4_294_967_296, 9),
    ] {
        assert_eq!(
            output_weight(Script::Legacy(len)),
            Ok(4 * (8 + width + len))
        );
    }
    assert_eq!(
        transaction_weight(253, &[taproot()], false),
        Ok(42 + 8 + 253 * 230 + 172)
    );
    let outputs = [taproot(); 252];
    assert_eq!(
        transaction_weight(1, &outputs, true),
        Ok(42 + 8 + 230 + 253 * 172)
    );
}

#[test]
fn reject_bad_rates_overflow_and_out_of_range_fees() {
    for rate in [0, MAX_MONEY + 1, u64::MAX] {
        assert_eq!(FeeRate::from_sat_per_kvb(rate), Err(Error::InvalidFeeRate));
    }
    let rate = FeeRate::from_sat_per_kvb(ofw_select::MAX_SANE_FEERATE_SAT_PER_KVB).unwrap();
    // At 10,000 sat/vB, 210 billion vbytes cost exactly MAX_MONEY.
    assert_eq!(rate.fee_for_weight(840_000_000_000), Ok(MAX_MONEY));
    assert_eq!(
        rate.fee_for_weight(840_000_000_001),
        Err(Error::AmountOutOfRange)
    );
    assert!(rate.fee_for_weight(u64::MAX).is_err());
    assert_eq!(
        transaction_weight(u64::MAX, &[taproot()], true),
        Err(Error::Overflow)
    );
    assert_eq!(
        output_weight(Script::Witness(u64::MAX)),
        Err(Error::Overflow)
    );
}

#[test]
fn fee_rate_stops_at_the_wallet_estimate_limit() {
    let limit = ofw_select::MAX_SANE_FEERATE_SAT_PER_KVB;
    assert_eq!(limit, 10_000_000);
    assert_eq!(
        FeeRate::from_sat_per_kvb(limit).unwrap().sat_per_kvb(),
        limit
    );
    for too_high in [limit + 1, 1_000_000_000, MAX_MONEY] {
        assert_eq!(
            FeeRate::from_sat_per_kvb(too_high),
            Err(Error::InvalidFeeRate)
        );
    }
}
