#![forbid(unsafe_code)]

use ofw_core_rpc::ChainNetwork;
use ofw_wallet::{
    format_btc, format_sats, parse_amount, parse_btc_to_sats, parse_sats, AmountUnit, FeeRate,
    WalletError, WalletNetwork, COINBASE_MATURITY, MAX_MONEY, SATS_PER_BTC,
};

fn assert_network_case(
    net: WalletNetwork,
    btc: bitcoin::Network,
    core: ChainNetwork,
    name: &str,
    hrp: &str,
    is_main: bool,
) {
    assert_eq!(net.to_bitcoin_network(), btc);
    assert_eq!(WalletNetwork::from_bitcoin_network(btc), net);
    assert_eq!(bitcoin::Network::from(net), btc);
    assert_eq!(WalletNetwork::from(btc), net);
    assert_eq!(net.to_core_network(), core);
    assert_eq!(WalletNetwork::from_core_network(core), net);
    assert_eq!(ChainNetwork::from(net), core);
    assert_eq!(WalletNetwork::from(core), net);
    assert_eq!((net.as_str(), net.to_string().as_str()), (name, name));
    assert_eq!(WalletNetwork::parse_name(name).unwrap(), net);
    assert_eq!((net.bech32_hrp(), net.is_mainnet()), (hrp, is_main));
    assert_eq!(net.to_network_kind().is_mainnet(), is_main);
}

#[test]
fn network_bijections_preserve_every_variant() {
    use bitcoin::Network as B;
    use ChainNetwork as C;
    use WalletNetwork as W;
    assert_network_case(W::Main, B::Bitcoin, C::Main, "main", "bc", true);
    assert_network_case(
        W::Testnet3,
        B::Testnet,
        C::Testnet3,
        "testnet3",
        "tb",
        false,
    );
    assert_network_case(
        W::Testnet4,
        B::Testnet4,
        C::Testnet4,
        "testnet4",
        "tb",
        false,
    );
    assert_network_case(W::Signet, B::Signet, C::Signet, "signet", "tb", false);
    assert_network_case(W::Regtest, B::Regtest, C::Regtest, "regtest", "bcrt", false);
    assert_eq!(W::parse_name("bitcoin").unwrap(), W::Main);
    assert_eq!(W::parse_name("test").unwrap(), W::Testnet3);
    assert_eq!(W::parse_name("testnet").unwrap(), W::Testnet3);
    assert_eq!(W::parse_name("mutinynet"), Err(WalletError::InvalidNetwork));
}

#[test]
fn btc_and_sats_parse_and_format_without_floats() {
    assert_eq!(
        (SATS_PER_BTC, MAX_MONEY, COINBASE_MATURITY),
        (100_000_000, 2_100_000_000_000_000, 100)
    );
    assert_eq!(parse_btc_to_sats("0").unwrap(), 0);
    assert_eq!(parse_btc_to_sats("0.00000000").unwrap(), 0);
    assert_eq!(parse_btc_to_sats("0.00000001").unwrap(), 1);
    assert_eq!(parse_btc_to_sats("1.5").unwrap(), 150_000_000);
    assert_eq!(parse_btc_to_sats("21000000").unwrap(), MAX_MONEY);
    assert_eq!(parse_btc_to_sats("21000000.00000000").unwrap(), MAX_MONEY);
    assert_eq!(format_btc(0), "0");
    assert_eq!(format_btc(1), "0.00000001");
    assert_eq!(format_btc(150_000_000), "1.5");
    assert_eq!(format_btc(100_000_010), "1.0000001");
    assert_eq!(format_btc(MAX_MONEY), "21000000");
    assert_eq!(parse_sats("0").unwrap(), 0);
    assert_eq!(parse_sats("2100000000000000").unwrap(), MAX_MONEY);
    assert_eq!(parse_amount("0.00000001", AmountUnit::Btc).unwrap(), 1);
    assert_eq!(parse_amount("12345", AmountUnit::Sats).unwrap(), 12_345);
    assert_eq!(format_sats(1, AmountUnit::Btc), "0.00000001");
    assert_eq!(format_sats(12_345, AmountUnit::Sats), "12345");
}

const BAD_BTC_INPUTS: [&str; 13] = [
    "",
    " ",
    "-1",
    "+1",
    ".5",
    "1.",
    "01",
    "00.1",
    "1e2",
    "0.000000001",
    "1.000000000",
    "1.2.3",
    "1_000",
];

#[test]
fn invalid_and_out_of_range_amounts_fail_closed() {
    for bad in BAD_BTC_INPUTS {
        assert_eq!(parse_btc_to_sats(bad), Err(WalletError::InvalidAmount));
    }
    assert_eq!(
        parse_btc_to_sats("21000000.00000001"),
        Err(WalletError::AmountOutOfRange)
    );
    assert_eq!(
        parse_btc_to_sats("99999999999999999999"),
        Err(WalletError::AmountOutOfRange)
    );
    assert_eq!(
        parse_sats("2100000000000001"),
        Err(WalletError::AmountOutOfRange)
    );
    assert_eq!(parse_sats("01"), Err(WalletError::InvalidAmount));
    assert_eq!(parse_sats(""), Err(WalletError::InvalidAmount));
}

#[test]
fn fee_rate_rejects_out_of_range_values() {
    assert_eq!(
        FeeRate::from_sat_per_kvb(0),
        Err(WalletError::InvalidFeeRate)
    );
    assert_eq!(
        FeeRate::from_sat_per_kvb(MAX_MONEY + 1),
        Err(WalletError::InvalidFeeRate)
    );
    assert_eq!(
        FeeRate::from_sat_per_vb(0),
        Err(WalletError::InvalidFeeRate)
    );
    let high = FeeRate::from_sat_per_vb(1_000_000).unwrap();
    assert_eq!(
        high.fee_for_vbytes(u64::MAX),
        Err(WalletError::AmountOutOfRange)
    );
    assert_eq!(
        high.fee_for_weight(u64::MAX),
        Err(WalletError::AmountOutOfRange)
    );
}

#[test]
fn fee_rate_computes_exact_ceiling_fees() {
    let min_relay = FeeRate::from_sat_per_kvb(1_000).unwrap();
    assert_eq!(min_relay.sat_per_kvb(), 1_000);
    assert_eq!(min_relay.fee_for_vbytes(0).unwrap(), 0);
    assert_eq!(min_relay.fee_for_vbytes(141).unwrap(), 141);
    assert_eq!(min_relay.fee_for_weight(564).unwrap(), 141);
    assert_eq!(min_relay.fee_for_weight(561).unwrap(), 141);
    let frac = FeeRate::from_sat_per_kvb(1_250).unwrap();
    assert_eq!(
        (
            frac.fee_for_vbytes(1).unwrap(),
            frac.fee_for_vbytes(4).unwrap()
        ),
        (2, 5)
    );
    assert_eq!(
        (
            frac.fee_for_weight(1).unwrap(),
            frac.fee_for_weight(16).unwrap()
        ),
        (1, 5)
    );
}
