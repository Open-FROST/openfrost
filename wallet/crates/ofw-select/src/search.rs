//! The search considers each input before trying the branch that skips the input.
//! Predecessor links let the search record each improved match in constant time.

use crate::automatic::total_value;
use crate::selection::Target;
use crate::weight::FIRST_WIDE_COUNT;
use crate::{add_money, Coin, Error, KEY_PATH_INPUT_WEIGHT, MAX_STANDARD_TX_WEIGHT};

/// The search tests at most this many candidates before choosing a match or falling back.
pub const MAX_BNB_STEPS: usize = 100_000;

#[derive(Clone, Copy, Default)]
struct Branch {
    next: usize,
    count: usize,
    effective: u64,
    remaining: u64,
    parent: Option<usize>,
}

impl Branch {
    fn include(&mut self, value: u64, input_fee: u64, link: usize) -> Result<u64, Error> {
        let effective = value.checked_sub(input_fee).ok_or(Error::Overflow)?;
        self.effective = add_money(self.effective, effective)?;
        self.parent = Some(link);
        self.count = self.count.checked_add(1).ok_or(Error::Overflow)?;
        // Standalone input fees overestimate aggregate fees. Restore their exact sum
        // before comparing with the rounded fee for this subset's actual weight.
        let n = u64::try_from(self.count).map_err(|_| Error::Overflow)?;
        add_money(
            self.effective,
            n.checked_mul(input_fee).ok_or(Error::Overflow)?,
        )
    }
}

// The weight limit rules out all CompactSize transitions after the first.
const _: () = assert!(MAX_STANDARD_TX_WEIGHT / KEY_PATH_INPUT_WEIGHT <= u16::MAX as u64);

struct WiderCount {
    required: u64,
    max_skips: usize,
    cheapest: Vec<u64>,
}

impl WiderCount {
    fn new(pool: &[Coin], target: &Target) -> Result<Option<Self>, Error> {
        let count = usize::from(FIRST_WIDE_COUNT);
        let Some(max_skips) = pool.len().checked_sub(count) else {
            return Ok(None);
        };
        let Some(required) = target.search_floor(count)? else {
            return Ok(None);
        };
        // The pool runs largest first. Its last k coins are the cheapest way
        // to add k inputs to any branch with at least k coins left.
        let mut cheapest = vec![0];
        let mut total = 0;
        for coin in pool.iter().rev().take(count) {
            total = add_money(total, coin.value)?;
            cheapest.push(total);
        }
        Ok(Some(Self {
            required,
            max_skips,
            cheapest,
        }))
    }

    fn reachable(&self, branch: Branch, total: u64, ceiling: u64) -> Result<bool, Error> {
        let skipped = branch
            .next
            .checked_sub(branch.count)
            .ok_or(Error::Overflow)?;
        let count = usize::from(FIRST_WIDE_COUNT);
        if skipped > self.max_skips || branch.count >= count {
            return Ok(false);
        }
        let extra = count.checked_sub(branch.count).ok_or(Error::Overflow)?;
        let minimum = add_money(total, self.cheapest[extra])?;
        // An underfunded minimum still leaves room for a larger combination.
        Ok(minimum
            .checked_sub(self.required)
            .is_none_or(|excess| excess <= ceiling))
    }
}

struct Search<'a> {
    target: &'a Target<'a>,
    input_fee: u64,
    cost: u64,
    wider: Option<WiderCount>,
    links: Vec<(usize, Option<usize>)>,
    best: Option<(u64, usize, usize)>,
}

impl<'a> Search<'a> {
    fn new(target: &'a Target<'a>, pool: &[Coin]) -> Result<Self, Error> {
        let input_fee = target.rate.fee_for_weight(KEY_PATH_INPUT_WEIGHT)?;
        let cost = target.change_cost()?;
        Ok(Self {
            target,
            input_fee,
            cost,
            wider: WiderCount::new(pool, target)?,
            links: Vec::new(),
            best: None,
        })
    }

    fn step(
        &mut self,
        pool: &[Coin],
        mut branch: Branch,
        stack: &mut Vec<Branch>,
    ) -> Result<(), Error> {
        let index = branch.next;
        let coin = pool[index];
        branch.next = index.checked_add(1).ok_or(Error::Overflow)?;
        branch.remaining = branch
            .remaining
            .checked_sub(coin.value)
            .ok_or(Error::Overflow)?;
        let more = branch.next < pool.len();
        let previous = branch;
        let with_total = branch.include(coin.value, self.input_fee, self.links.len())?;
        let without = with_total.checked_sub(coin.value).ok_or(Error::Overflow)?;
        let Some(required) = self.target.search_floor(branch.count)? else {
            return Ok(());
        };
        if more && add_money(without, branch.remaining)? >= required {
            stack.push(previous);
        }
        self.links.push((index, previous.parent));
        if self.consider(branch, with_total, required)? && more {
            stack.push(branch);
        }
        Ok(())
    }

    fn consider(&mut self, branch: Branch, total: u64, required: u64) -> Result<bool, Error> {
        let count = branch.count;
        if total < required {
            let next = count.checked_add(1).ok_or(Error::Overflow)?;
            let available = add_money(total, branch.remaining)?;
            return Ok(self
                .target
                .search_floor(next)?
                .is_some_and(|floor| available >= floor));
        }
        let excess = total.checked_sub(required).ok_or(Error::Overflow)?;
        let link = self.links.len().checked_sub(1).ok_or(Error::Overflow)?;
        let score = (excess, count, link);
        if excess <= self.cost && self.best.is_none_or(|best| score < best) {
            match self.target.change(count, total) {
                Ok(None) => self.best = Some(score),
                Ok(Some(_)) => (),
                Err(Error::TooSmall) => return Ok(true),
                Err(err) => return Err(err),
            }
        }
        // Only a wider CompactSize count can offset the next input's effective value.
        let ceiling = self.best.map_or(self.cost, |best| best.0);
        match &self.wider {
            Some(wider) => wider.reachable(branch, total, ceiling),
            None => Ok(false),
        }
    }

    fn picks(&self, pool: &[Coin]) -> Option<Vec<Coin>> {
        let (_, count, last) = self.best?;
        let mut result = Vec::with_capacity(count);
        let mut cursor = Some(last);
        while let Some(link) = cursor {
            let (index, previous) = self.links[link];
            result.push(pool[index]);
            cursor = previous;
        }
        result.reverse();
        Some(result)
    }
}

pub(crate) fn find(pool: &[Coin], target: &Target) -> Result<(Option<Vec<Coin>>, usize), Error> {
    let mut search = Search::new(target, pool)?;
    let remaining = total_value(pool)?;
    let mut stack = Vec::new();
    if !pool.is_empty() && remaining >= target.needed(1)? {
        stack.push(Branch {
            remaining,
            ..Branch::default()
        });
    }
    let mut steps = 0;
    for step in 1..=MAX_BNB_STEPS {
        let Some(branch) = stack.pop() else { break };
        steps = step;
        search.step(pool, branch, &mut stack)?;
        if matches!(search.best, Some((0, 1, _))) {
            break;
        }
    }
    Ok((search.picks(pool), steps))
}
