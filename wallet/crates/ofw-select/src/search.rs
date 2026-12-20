//! The search considers each input before trying the branch that skips the input.
//! Predecessor links let the search record each improved match in constant time.

use crate::automatic::total_value;
use crate::selection::Target;
use crate::weight::FIRST_WIDE_COUNT;
use crate::{add_money, Coin, Error, KEY_PATH_INPUT_WEIGHT, MAX_STANDARD_TX_WEIGHT};

/// The search tests at most this many candidates before choosing a match or falling back.
pub const MAX_BNB_STEPS: usize = 100_000;

// A payment minimizes changeless excess. A replacement minimizes the actual fee
// over its fixed recipients, including any fee for creating a change output.
pub(crate) trait Goal {
    fn search_floor(&self, count: usize) -> Result<Option<u64>, Error>;

    fn funded(
        &self,
        branch: Branch,
        required: u64,
        best: Option<(u64, usize)>,
    ) -> Result<Candidate, Error>;
}

pub(crate) struct Candidate {
    pub score: Option<u64>,
    pub extend: bool,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Branch {
    next: usize,
    pub(crate) count: usize,
    pub(crate) total: u64,
    remaining: u64,
    parent: Option<usize>,
}

struct Search<'a> {
    goal: &'a dyn Goal,
    links: Vec<(usize, Option<usize>)>,
    best: Option<(u64, usize, usize)>,
}

impl<'a> Search<'a> {
    fn new(goal: &'a dyn Goal) -> Self {
        Self {
            goal,
            links: Vec::new(),
            best: None,
        }
    }

    fn walk(&mut self, pool: &[Coin], mut stack: Vec<Branch>) -> Result<usize, Error> {
        let mut steps = 0;
        for step in 1..=MAX_BNB_STEPS {
            let Some(branch) = stack.pop() else { break };
            steps = step;
            self.step(pool, branch, &mut stack)?;
            if matches!(self.best, Some((0, 1, _))) {
                break;
            }
        }
        Ok(steps)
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
        branch.total = add_money(branch.total, coin.value)?;
        branch.count = branch.count.checked_add(1).ok_or(Error::Overflow)?;
        branch.parent = Some(self.links.len());
        let Some(required) = self.goal.search_floor(branch.count)? else {
            return Ok(());
        };
        if more && add_money(previous.total, branch.remaining)? >= required {
            stack.push(previous);
        }
        self.links.push((index, previous.parent));
        if self.consider(branch, required)? && more {
            stack.push(branch);
        }
        Ok(())
    }

    fn consider(&mut self, branch: Branch, required: u64) -> Result<bool, Error> {
        let Branch { count, total, .. } = branch;
        if total < required {
            let next = count.checked_add(1).ok_or(Error::Overflow)?;
            let available = add_money(total, branch.remaining)?;
            return Ok(self
                .goal
                .search_floor(next)?
                .is_some_and(|floor| available >= floor));
        }
        let best = self.best.map(|(score, inputs, _)| (score, inputs));
        let candidate = self.goal.funded(branch, required, best)?;
        if let Some(score) = candidate.score {
            let link = branch.parent.ok_or(Error::Overflow)?;
            let key = (score, count, link);
            if self.best.is_none_or(|old| key < old) {
                self.best = Some(key);
            }
        }
        Ok(candidate.extend)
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

    fn reachable(&self, branch: Branch, ceiling: u64) -> Result<bool, Error> {
        let skipped = branch
            .next
            .checked_sub(branch.count)
            .ok_or(Error::Overflow)?;
        let count = usize::from(FIRST_WIDE_COUNT);
        if skipped > self.max_skips || branch.count >= count {
            return Ok(false);
        }
        let extra = count.checked_sub(branch.count).ok_or(Error::Overflow)?;
        let minimum = add_money(branch.total, self.cheapest[extra])?;
        // An underfunded minimum still leaves room for a larger combination.
        Ok(minimum
            .checked_sub(self.required)
            .is_none_or(|excess| excess <= ceiling))
    }
}

struct Payment<'a> {
    target: &'a Target<'a>,
    cost: u64,
    wider: Option<WiderCount>,
}

impl Goal for Payment<'_> {
    fn search_floor(&self, count: usize) -> Result<Option<u64>, Error> {
        self.target.search_floor(count)
    }

    fn funded(
        &self,
        branch: Branch,
        required: u64,
        best: Option<(u64, usize)>,
    ) -> Result<Candidate, Error> {
        let Branch { count, total, .. } = branch;
        let excess = total.checked_sub(required).ok_or(Error::Overflow)?;
        let mut score = None;
        if excess <= self.cost && best.is_none_or(|old| (excess, count) < old) {
            match self.target.change(count, total) {
                Ok(None) => score = Some(excess),
                Ok(Some(_)) => (),
                Err(Error::TooSmall) => {
                    return Ok(Candidate {
                        score: None,
                        extend: true,
                    })
                }
                Err(err) => return Err(err),
            }
        }
        // Only a wider CompactSize count can offset the next input's effective value.
        let ceiling = score.or(best.map(|b| b.0)).unwrap_or(self.cost);
        let extend = match &self.wider {
            Some(wider) => wider.reachable(branch, ceiling)?,
            None => false,
        };
        Ok(Candidate { score, extend })
    }
}

pub(crate) fn find(pool: &[Coin], target: &Target) -> Result<(Option<Vec<Coin>>, usize), Error> {
    let goal = Payment {
        target,
        cost: target.change_cost()?,
        wider: WiderCount::new(pool, target)?,
    };
    if !pool.is_empty() {
        target.needed(1)?;
    }
    find_with(pool, &goal, 0)
}

pub(crate) fn find_with(
    pool: &[Coin],
    goal: &dyn Goal,
    initial: u64,
) -> Result<(Option<Vec<Coin>>, usize), Error> {
    let mut search = Search::new(goal);
    let remaining = total_value(pool)?;
    let mut stack = Vec::new();
    let available = add_money(initial, remaining)?;
    if !pool.is_empty()
        && goal
            .search_floor(1)?
            .is_some_and(|floor| available >= floor)
    {
        stack.push(Branch {
            total: initial,
            remaining,
            ..Branch::default()
        });
    }
    let steps = search.walk(pool, stack)?;
    Ok((search.picks(pool), steps))
}
