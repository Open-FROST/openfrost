use super::*;

const DEMO_TIME: &str = "2026-12-21T12:00:00Z";

impl Workspace {
    pub(in crate::workspace) fn check_send(&mut self) {
        if self.flow.plan.is_some() && !self.valid_review() {
            self.invalidate_review();
        }
    }

    fn valid_review(&self) -> bool {
        let coins = self.current_coins();
        let f = &self.flow;
        let Some(review) = &f.plan else {
            return false;
        };
        f.draft
            .recheck(&self.receive.book, &coins, &f.saved)
            .is_ok_and(|now| now.diagram() == review.diagram())
    }

    pub(super) fn post(&mut self) {
        if self.flow.stage != Stage::Ready || !self.valid_review() {
            self.invalidate_review();
            return;
        }
        let (Some(model), Some(plan)) = (self.flow.labelled(), self.flow.plan.as_ref()) else {
            self.invalidate_review();
            return;
        };
        let fee = plan.selection().fee;
        let Some(txid) = self.next_id() else {
            self.invalidate_review();
            return;
        };
        let spent: BTreeSet<_> = model.inputs.iter().map(|i| &i.outpoint).collect();
        let mut coins = self.current_coins();
        coins.retain(|coin| !spent.contains(&coin.outpoint));
        let mut received = self.receive.book.record_demo(&model, &txid);
        // Selection bounds both sums by the supply. A self transfer costs only its fee.
        let inputs: u64 = model.inputs.iter().filter_map(|i| i.value_sats).sum();
        let debit = inputs - received.iter().map(|coin| coin.amount).sum::<u64>();
        received.extend(coins);
        self.coins = Records::new(received.into_iter().map(Output::from).collect());
        self.record(txid, fee, debit);
    }
    fn record(&mut self, txid: String, fee: u64, debit: u64) {
        let mut rows = self.history.rows.clone();
        rows.insert(
            0,
            Transaction {
                txid,
                time: DEMO_TIME.into(),
                confirmations: 0,
                net: -(debit as i64),
                fee,
                label: Some(self.flow.draft.label.clone()),
            },
        );
        self.history = Records::new(rows);
        // A simulated payment cannot repair an inconsistent source snapshot.
        let coins = ofw_ui::checked_sum_sats(self.coins.rows.iter().map(|c| c.coin.amount));
        self.flow.balance = coins
            .filter(|&total| self.flow.balance.and_then(|n| n.checked_sub(debit)) == Some(total));
        self.flow.reset();
        self.flow.stage = Stage::Done;
        self.flow.posted = true;
    }

    fn next_id(&mut self) -> Option<String> {
        let mut n = match self.receive.book.last_demo {
            None => u64::MAX,
            Some(id) => id.checked_sub(1)?,
        };
        loop {
            let id = format!("{n:064x}");
            let taken = self.uses_id(&id);
            if !taken {
                self.receive.book.last_demo = Some(n);
                return Some(id);
            }
            n = n.checked_sub(1)?;
        }
    }
}

impl Workspace {
    fn uses_id(&self, id: &str) -> bool {
        let matches = |point: &String| {
            point
                .split_once(':')
                .is_some_and(|(tx, _)| tx.eq_ignore_ascii_case(id))
        };
        let mut drafts = std::iter::once(&self.flow.draft).chain(&self.flow.saved);
        self.history
            .rows
            .iter()
            .any(|t| t.txid.eq_ignore_ascii_case(id))
            || self.coins.rows.iter().any(|c| matches(&c.coin.outpoint))
            || self
                .receive
                .book
                .addresses()
                .any(|a| a.outpoint.as_ref().is_some_and(matches))
            || drafts.any(|d| d.picks.iter().flatten().chain(d.notes.keys()).any(matches))
    }
}
