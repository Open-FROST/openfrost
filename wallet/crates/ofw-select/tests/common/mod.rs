use ofw_select::{Coin, FeeRate, OutPoint, Recipient, Script};

pub fn coin(vout: u32, value: u64) -> Coin {
    Coin {
        outpoint: OutPoint {
            txid: [0x42; 32],
            vout,
        },
        value,
        frozen: false,
        confirmed: true,
    }
}

pub fn pay(value: u64) -> Recipient {
    Recipient {
        script: Script::P2TR,
        value,
    }
}

pub fn rate(sats: u64) -> FeeRate {
    FeeRate::from_sat_per_kvb(sats).unwrap()
}
