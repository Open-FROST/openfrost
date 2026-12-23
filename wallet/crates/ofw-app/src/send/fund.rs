use super::{Draft, Problem};
use ofw_select::{Coin, Error, FeeRate, OutPoint, Policy, Recipient, Script, Selection};
use ofw_wallet::{parse_sats, Bip21Uri};
use std::collections::BTreeSet;

const POLICY: Policy = Policy::ConfirmedOnly;
pub(super) const MAX: &str = "max";

pub(super) fn select(
    d: &Draft,
    coins: &[crate::Coin],
    uris: &[Bip21Uri],
) -> Result<Selection, Problem> {
    let rate = rate(&d.rate)?;
    let pool = pool(d, coins)?;
    let outputs = match payments(d, uris)? {
        Payments::Max(script) => {
            return ofw_select::send_max(&pool, script, rate, max_policy(d))
                .map_err(Problem::Select);
        }
        Payments::Fixed(outputs) => outputs,
    };
    if d.picks.is_some() {
        ofw_select::manual(&pool, &outputs, rate)
    } else {
        ofw_select::automatic(&pool, &outputs, rate, POLICY)
    }
    .map_err(Problem::Select)
}

enum Payments {
    Max(Script),
    Fixed(Vec<Recipient>),
}

fn payments(d: &Draft, uris: &[Bip21Uri]) -> Result<Payments, Problem> {
    if d.payees.len() != uris.len() {
        return Err(Problem::Address(d.payees.len().min(uris.len())));
    }
    if let ([uri], [payee]) = (uris, d.payees.as_slice()) {
        if send_max(uri, &payee.amount) {
            return Ok(Payments::Max(script(uri)));
        }
    }
    let mut outputs = Vec::with_capacity(uris.len());
    let mut total = 0;
    for (index, (uri, p)) in uris.iter().zip(&d.payees).enumerate() {
        let output = recipient(index, uri, &p.amount)?;
        total += output.value;
        if total > ofw_select::MAX_MONEY {
            return Err(Problem::Select(Error::AmountOutOfRange));
        }
        outputs.push(output);
    }
    Ok(Payments::Fixed(outputs))
}

fn max_policy(d: &Draft) -> Policy {
    if d.picks.is_some() {
        Policy::IncludeUnconfirmed
    } else {
        POLICY
    }
}

fn script(uri: &Bip21Uri) -> Script {
    let script = uri.address().script_pubkey();
    if script.is_witness_program() {
        Script::Witness(script.len() as u64)
    } else {
        Script::Legacy(script.len() as u64)
    }
}

fn send_max(uri: &Bip21Uri, amount: &str) -> bool {
    amount.eq_ignore_ascii_case(MAX) && uri.amount_sats().is_none()
}

impl Draft {
    pub(crate) fn amount_problem(
        &self,
        index: usize,
        uri: &Bip21Uri,
        amount: &str,
    ) -> Option<Problem> {
        if self.payees.len() == 1 && send_max(uri, amount) {
            return None;
        }
        recipient(index, uri, amount).err()
    }
}

fn recipient(i: usize, uri: &Bip21Uri, text: &str) -> Result<Recipient, Problem> {
    let value = if text.is_empty() {
        uri.amount_sats().ok_or(Problem::Amount(i))?
    } else {
        let value = parse_sats(text).map_err(|_| Problem::Amount(i))?;
        if uri.amount_sats().is_some_and(|v| v != value) {
            return Err(Problem::Amount(i));
        }
        value
    };
    let script = script(uri);
    let minimum = ofw_select::dust_limit(script).map_err(Problem::Select)?;
    if value < minimum {
        return Err(Problem::Select(Error::Dust { index: i, minimum }));
    }
    Ok(Recipient { value, script })
}

fn picked(set: &BTreeSet<String>) -> Result<BTreeSet<OutPoint>, Problem> {
    set.iter().map(|key| point(key)).collect()
}

fn pool(d: &Draft, coins: &[crate::Coin]) -> Result<Vec<Coin>, Problem> {
    let picks = d.picks.as_ref().map(picked).transpose()?;
    let mut result = Vec::new();
    let mut seen = BTreeSet::new();
    for c in coins {
        let outpoint = point(&c.outpoint)?;
        if !seen.insert(outpoint) {
            return Err(Problem::Select(Error::Duplicate(outpoint)));
        }
        if picks.as_ref().is_none_or(|p| p.contains(&outpoint)) {
            result.push(Coin {
                outpoint,
                value: c.amount,
                frozen: c.frozen,
                confirmed: c.confirmations > 0,
            });
        }
    }
    if picks
        .as_ref()
        .is_some_and(|p| p.is_empty() || p.len() != result.len())
    {
        return Err(Problem::Coin);
    }
    checked_pool(result, d.picks.is_some())
}
fn checked_pool(pool: Vec<Coin>, manual: bool) -> Result<Vec<Coin>, Problem> {
    if manual {
        let frozen: Vec<_> = pool
            .iter()
            .filter(|c| c.frozen)
            .map(|c| c.outpoint)
            .collect();
        if !frozen.is_empty() {
            return Err(Problem::Select(Error::Frozen(frozen)));
        }
    }
    Ok(pool)
}

pub(crate) fn point(text: &str) -> Result<OutPoint, Problem> {
    let (hex, index) = crate::outpoint::validated(text)
        .split_once(':')
        .ok_or(Problem::Coin)?;
    let mut txid = [0; 32];
    for (byte, pair) in txid.iter_mut().rev().zip(hex.as_bytes().chunks_exact(2)) {
        let digits = std::str::from_utf8(pair).map_err(|_| Problem::Coin)?;
        *byte = u8::from_str_radix(digits, 16).map_err(|_| Problem::Coin)?;
    }
    Ok(OutPoint {
        txid,
        vout: index.parse().map_err(|_| Problem::Coin)?,
    })
}

fn rate(text: &str) -> Result<FeeRate, Problem> {
    let rate = parse_sats(text)
        .ok()
        .and_then(|n| ofw_wallet::FeeRate::from_sat_per_vb(n).ok())
        .ok_or(Problem::Select(Error::InvalidFeeRate))?;
    FeeRate::from_sat_per_kvb(rate.sat_per_kvb()).map_err(Problem::Select)
}

#[test]
fn stale_uri_list_cannot_index_missing_payees() {
    let mut d = Draft::default();
    d.payees.clear();
    let uri = super::parse(
        "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c",
        0,
    )
    .unwrap();
    assert!(select(&d, &crate::fixtures::normal().coins, &[uri]).is_err());
}
