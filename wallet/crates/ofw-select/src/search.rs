//! The search considers each input before trying the branch that skips the input.
//! Predecessor links let the search record each improved match in constant time.

use crate::automatic::total_value;
use crate::selection::Target;
use crate::weight::extra_count_weight;
use crate::{add_money, Coin, Error, KEY_PATH_INPUT_WEIGHT};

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

struct Search<'a> {
    target: &'a Target<'a>,
    input_fee: u64,
    cost: u64,
    max_count_weight: u64,
    links: Vec<(usize, Option<usize>)>,
    best: Option<(u64, usize, usize)>,
}

impl<'a> Search<'a> {
    fn new(target: &'a Target<'a>, size: usize) -> Result<Self, Error> {
        let input_fee = target.rate.fee_for_weight(KEY_PATH_INPUT_WEIGHT)?;
        let cost = target.change_cost()?;
        let count = u64::try_from(size).map_err(|_| Error::Overflow)?;
        Ok(Self {
            target,
            input_fee,
            cost,
            max_count_weight: extra_count_weight(count)?,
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
        self.can_improve(count, excess)
    }

    fn can_improve(&self, count: usize, excess: u64) -> Result<bool, Error> {
        // Only a wider CompactSize count can offset the next input's effective value.
        let n = u64::try_from(count).map_err(|_| Error::Overflow)?;
        let growth = self
            .max_count_weight
            .checked_sub(extra_count_weight(n)?)
            .ok_or(Error::Overflow)?;
        let possible = self.target.rate.fee_for_weight(growth)?;
        let ceiling = self.best.map_or(self.cost, |best| best.0);
        Ok(growth != 0 && excess <= add_money(ceiling, possible)?)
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
    let mut search = Search::new(target, pool.len())?;
    let remaining = total_value(pool)?;
    let mut stack = Vec::new();
    if !pool.is_empty() && remaining >= target.needed(1)? {
        stack.push(Branch {
            remaining,
            ..Branch::default()
        });
    }
    for _ in 0..MAX_BNB_STEPS {
        let Some(branch) = stack.pop() else { break };
        search.step(pool, branch, &mut stack)?;
        if matches!(search.best, Some((0, 1, _))) {
            break;
        }
    }
    Ok((search.picks(pool), search.links.len()))
}
