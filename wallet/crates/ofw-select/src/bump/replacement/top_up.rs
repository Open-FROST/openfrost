//! The original outpoints stay fixed while the selector searches the confirmed pool.

use super::{BumpError, Funding, Replacement, Target, TxFee};
use crate::automatic::{largest_first, total_value, PrefixGoal};
use crate::search::{find_with, Branch, Candidate, Goal};
use crate::{add_money, Coin, Error};

pub(super) struct Plan {
    pub tx: TxFee,
    pub change: Option<u64>,
    pub extra_fee: u64,
}

struct TopUp<'a> {
    policy: &'a Replacement,
    payment: &'a Target<'a>,
    original_count: usize,
    change_cost: u64,
}

pub(super) fn choose(
    policy: &Replacement,
    payment: &Target<'_>,
    funds: &mut Funding,
    input_cost: u64,
) -> Result<Plan, BumpError> {
    let outputs = &payment.payments;
    let change_weight = outputs
        .weight(1, true)?
        .checked_sub(outputs.weight(1, false)?)
        .ok_or(Error::Overflow)?;
    let goal = TopUp {
        policy,
        payment,
        original_count: funds.inputs.len(),
        // This comparison threshold is not a transaction amount.
        change_cost: input_cost
            .checked_add(policy.cost(change_weight)?)
            .ok_or(Error::Overflow)?,
    };
    goal.select(funds)
}

impl TopUp<'_> {
    fn select(&self, funds: &mut Funding) -> Result<Plan, BumpError> {
        let required = self.required(0)?;
        let mut original = None;
        if funds.total >= required {
            match self.plan(0, funds.total, required) {
                Ok(plan) => {
                    let paid = add_money(self.payment.payments.amount, plan.tx.fee)?;
                    if self.search_floor(1)?.is_none_or(|floor| floor >= paid) {
                        return Ok(plan);
                    }
                    original = Some(plan);
                }
                // A second input can restore the minimum size after change drops out.
                Err(Error::TooSmall) => (),
                Err(err) => return Err(err.into()),
            }
        }
        if let Some(picks) = self.picks(funds)? {
            let total = add_money(funds.total, total_value(&picks)?)?;
            let plan = self.plan(picks.len(), total, self.required(picks.len())?)?;
            if original.as_ref().is_none_or(|old| plan.tx.fee < old.tx.fee) {
                funds.add_picks(&picks)?;
                return Ok(plan);
            }
        }
        match original {
            Some(plan) => Ok(plan),
            None => self.fallback(funds, required),
        }
    }

    fn picks(&self, funds: &Funding) -> Result<Option<Vec<Coin>>, Error> {
        let pool = funds.remaining();
        let Some((coin, paid)) = self.single(funds)? else {
            return Ok(find_with(pool, self, funds.total)?.0);
        };
        // A larger subset can only win if its minimum beats the single coin.
        if self.search_floor(2)?.is_some_and(|floor| floor < paid) {
            if let (Some(picks), _) = find_with(pool, self, funds.total)? {
                let total = add_money(funds.total, total_value(&picks)?)?;
                let plan = self.plan(picks.len(), total, self.required(picks.len())?)?;
                if add_money(self.payment.payments.amount, plan.tx.fee)? < paid {
                    return Ok(Some(picks));
                }
            }
        }
        Ok(Some(vec![coin]))
    }

    fn single(&self, funds: &Funding) -> Result<Option<(Coin, u64)>, Error> {
        let Some(required) = self.search_floor(1)? else {
            return Ok(None);
        };
        let pool = funds.remaining();
        let Some(smallest) = smallest_sufficient(pool, required.saturating_sub(funds.total)) else {
            return Ok(None);
        };
        // The smallest coin minimizes dropped change. All coins large enough
        // to return change pay the same fee, so one other quote suffices.
        let mut best = None;
        for coin in [smallest, pool[0]] {
            let total = add_money(funds.total, coin.value)?;
            let plan = match self.plan(1, total, required) {
                Ok(plan) => plan,
                Err(Error::ExcessFee { .. } | Error::TooLarge) => continue,
                Err(err) => return Err(err),
            };
            let paid = add_money(self.payment.payments.amount, plan.tx.fee)?;
            if best.is_none_or(|(_, price)| paid < price) {
                best = Some((coin, paid));
            }
        }
        Ok(best)
    }

    fn count(&self, added: usize) -> Result<usize, Error> {
        self.original_count
            .checked_add(added)
            .ok_or(Error::Overflow)
    }

    fn required(&self, added: usize) -> Result<u64, Error> {
        let (weight, _) = self.payment.quote(self.count(added)?, false)?;
        add_money(self.payment.payments.amount, self.policy.fee(weight)?)
    }

    fn full_weight(&self, added: usize) -> Result<u64, Error> {
        let count = u64::try_from(self.count(added)?).map_err(|_| Error::Overflow)?;
        self.payment.payments.weight(count, true)
    }

    fn plan(&self, added: usize, total: u64, required: u64) -> Result<Plan, Error> {
        let budget = total
            .checked_sub(self.payment.payments.amount)
            .ok_or(Error::Overflow)?;
        let count = self.count(added)?;
        let full = self.full_weight(added)?;
        let change = self.policy.change(budget, full)?;
        let (weight, extra_fee) = if change.is_some() {
            (full, 0)
        } else {
            let extra_fee = total.checked_sub(required).ok_or(Error::Overflow)?;
            if added > 0 && extra_fee > self.change_cost {
                return Err(Error::ExcessFee {
                    extra_fee,
                    change_cost: self.change_cost,
                });
            }
            (self.payment.quote(count, false)?.0, extra_fee)
        };
        crate::weight::check_minimum(count, weight)?;
        let fee = budget
            .checked_sub(change.unwrap_or_default())
            .ok_or(Error::Overflow)?;
        Ok(Plan {
            tx: TxFee { weight, fee },
            change,
            extra_fee,
        })
    }

    fn fallback(&self, funds: &mut Funding, required: u64) -> Result<Plan, BumpError> {
        let gap = required.saturating_sub(funds.total);
        match largest_first(funds.remaining(), self, funds.total, gap) {
            Ok((plan, picks)) => {
                funds.add_picks(&picks)?;
                Ok(plan)
            }
            Err(Error::Insufficient { shortfall: 0 }) => Err(Error::TooSmall.into()),
            Err(Error::Insufficient { shortfall }) => {
                funds.check_frozen()?;
                Err(BumpError::NoCoins { shortfall })
            }
            Err(err) => Err(err.into()),
        }
    }
}

impl PrefixGoal for TopUp<'_> {
    type Output = (Plan, Vec<Coin>);

    fn needed(&self, count: usize) -> Result<u64, Error> {
        self.required(count)
    }

    fn covers_cost(&self, count: usize, total: u64) -> Result<bool, Error> {
        let outputs = &self.payment.payments;
        let n = u64::try_from(self.count(count)?).map_err(|_| Error::Overflow)?;
        match self.policy.fee(outputs.weight(n, false)?) {
            Ok(fee) => Ok(total.checked_sub(outputs.amount).is_some_and(|v| v >= fee)),
            Err(Error::AmountOutOfRange) => Ok(false),
            Err(err) => Err(err),
        }
    }

    fn accept(
        &self,
        pool: &[Coin],
        count: usize,
        total: u64,
        required: u64,
    ) -> Result<Self::Output, Error> {
        match self.plan(count, total, required) {
            Ok(plan) => return Ok((plan, pool[..count].to_vec())),
            Err(Error::TooLarge) => (),
            Err(err) => return Err(err),
        }
        // Only change is overweight. Try a smaller last coin without consuming
        // anything from the pool until a complete plan wins.
        let (last, prefix) = pool[..count].split_last().ok_or(Error::Overflow)?;
        let base = total.checked_sub(last.value).ok_or(Error::Overflow)?;
        let tail = &pool[count..];
        let needed = required.saturating_sub(base);
        let coin = smallest_sufficient(tail, needed).ok_or(Error::TooLarge)?;
        let plan = self.plan(count, add_money(base, coin.value)?, required)?;
        let mut picks = prefix.to_vec();
        picks.push(coin);
        Ok((plan, picks))
    }
}

fn smallest_sufficient(pool: &[Coin], needed: u64) -> Option<Coin> {
    let end = pool.partition_point(|c| c.value >= needed);
    let value = pool[..end].last()?.value;
    let first = pool.partition_point(|c| c.value > value);
    pool.get(first).copied()
}

impl Goal for TopUp<'_> {
    fn search_floor(&self, count: usize) -> Result<Option<u64>, Error> {
        match self.required(count) {
            Err(Error::TooLarge | Error::AmountOutOfRange) => Ok(None),
            result => result.map(Some),
        }
    }

    fn funded(
        &self,
        branch: Branch,
        required: u64,
        best: Option<(u64, usize)>,
    ) -> Result<Candidate, Error> {
        let (count, total) = (branch.count, branch.total);
        // Compare actual outlay so a cheaper dropped remainder beats an extra input.
        let score = match self.plan(count, total, required) {
            Ok(plan) => Some(add_money(self.payment.payments.amount, plan.tx.fee)?),
            Err(Error::TooLarge | Error::ExcessFee { .. }) => None,
            Err(err) => return Err(err),
        };
        let next = count.checked_add(1).ok_or(Error::Overflow)?;
        // A tie with another branch may use fewer inputs. A tie here cannot.
        let extend = self.search_floor(next)?.is_some_and(|floor| {
            score.is_none_or(|paid| floor < paid) && best.is_none_or(|(paid, _)| floor <= paid)
        });
        Ok(Candidate { score, extend })
    }
}
