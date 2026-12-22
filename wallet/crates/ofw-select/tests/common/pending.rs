use ofw_select::Coin;

pub fn coin(vout: u32, value: u64) -> Coin {
    const UNCONFIRMED_TXID: [u8; 32] = [0x24; 32];
    let mut coin = crate::common::coin(vout, value);
    coin.outpoint.txid = UNCONFIRMED_TXID;
    coin.confirmed = false;
    coin
}
