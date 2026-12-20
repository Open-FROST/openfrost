//! The original outpoints stay fixed while the selector searches the confirmed pool.

use super::{BumpError, Funding, Replacement, Target, TxFee};
use crate::automatic::total_value;
use crate::search::{find_with, Branch, Candidate, Goal};
use crate::{add_money, Coin, Error, MAX_STANDARD_TX_WEIGHT};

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
        change_cost: add_money(input_cost, policy.cost(change_weight)?)?,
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
            None => self.largest_first(funds),
        }
    }

    fn picks(&self, funds: &Funding) -> Result<Option<Vec<Coin>>, Error> {
        let pool = funds.remaining();
        // An exact single coin is optimal and can lie beyond the search budget.
        if let Some(floor) = self.search_floor(1)? {
            let needed = floor.saturating_sub(funds.total);
            let first = pool.partition_point(|c| c.value > needed);
            if let Some(&coin) = pool.get(first).filter(|c| c.value == needed) {
                return Ok(Some(vec![coin]));
            }
        }
        Ok(find_with(pool, self, funds.total)?.0)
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

    fn largest_first(&self, funds: &mut Funding) -> Result<Plan, BumpError> {
        let mut rejected = None;
        loop {
            let added = funds.added_inputs()?;
            let required = self.required(added)?;
            if funds.total >= required {
                if self.full_weight(added)? > MAX_STANDARD_TX_WEIGHT {
                    funds.fit_last(required)?;
                }
                match self.plan(added, funds.total, required) {
                    Err(Error::TooSmall) if !funds.remaining().is_empty() => (),
                    Err(err @ Error::ExcessFee { .. }) => {
                        rejected.get_or_insert(err.into());
                    }
                    result => return result.map_err(Into::into),
                }
            }
            if !funds.extend()? {
                if let Some(err) = rejected {
                    return Err(err);
                }
                funds.check_frozen()?;
                let shortfall = required.checked_sub(funds.total).ok_or(Error::Overflow)?;
                return Err(BumpError::NoCoins { shortfall });
            }
        }
    }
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
