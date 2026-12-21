use super::*;

const DEMO_TIME: &str = "2026-12-21T12:00:00Z";

impl Workspace {
    pub(in crate::workspace) fn check_send(&mut self) {
        if self.flow.plan.is_some() && !self.valid_review() {
            let _ = self.flow.read(self.layer.background_mut());
            self.flow.edit();
            self.flow.dirty = true;
            let reason = "Payment changed. Review it again.";
            self.flow.error = Some((None, reason.into()));
            self.receive.announcement = Some(Announcement::assertive(reason));
        }
    }

    fn valid_review(&mut self) -> bool {
        let coins = self.current_coins();
        let f = &mut self.flow;
        let Some(review) = &f.plan else {
            return false;
        };
        f.draft
            .review(&mut self.receive.book, &coins, &f.saved)
            .is_ok_and(|now| now.diagram() == review.diagram())
    }

    pub(super) fn post(&mut self) {
        if self.flow.stage != Stage::Ready || !self.valid_review() {
            return;
        }
        let Some(model) = self.flow.labelled() else {
            return;
        };
        let Some(plan) = self.flow.plan.as_ref() else {
            return;
        };
        let fee = plan.selection().fee;
        let txid = self.next_id();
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
                label: Some(self.flow.label.clone()),
            },
        );
        self.history = Records::new(rows);
        self.flow.balance = self.flow.balance.and_then(|n| n.checked_sub(debit));
        self.flow.reset();
        self.flow.stage = Stage::Done;
        self.flow.posted = true;
    }

    fn next_id(&self) -> String {
        let mut n = u64::MAX;
        loop {
            let id = format!("{n:064x}");
            if !self
                .history
                .rows
                .iter()
                .any(|t| t.txid.eq_ignore_ascii_case(&id))
                && !self.coins.rows.iter().any(|c| {
                    c.coin
                        .outpoint
                        .split_once(':')
                        .is_some_and(|(t, _)| t.eq_ignore_ascii_case(&id))
                })
            {
                return id;
            }
            n -= 1;
        }
    }
}
