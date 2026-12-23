use super::*;

impl Flow {
    pub(super) fn warning(&self, theme: &Theme) -> Column {
        self.page("Check the recipient")
            .push(
                Label::new("Recipient address reused")
                    .style(TextStyle::Strong)
                    .color(theme.wait),
            )
            .push(Label::new("This address appears in another payment,").muted())
            .push(Label::new("output or draft. It can link payments.").muted())
            .push(
                Row::new()
                    .gap(GAP)
                    .push(self.button("Edit payment", Act::Edit))
                    .push(self.button("Continue", Act::Continue).primary()),
            )
    }

    pub(super) fn review(&mut self, theme: &Theme) -> Column {
        let Some(plan) = self.plan.as_ref() else {
            return Column::new();
        };
        let mut page = Column::new()
            .gap(GAP)
            .padding(Padding::xy(MARGIN, GAP))
            .push(Marker::heading());
        let diagram = TxDiagram::new(plan.diagram().clone());
        page = self
            .hint(page, None, theme)
            .push(self.button("Payment details", Act::Details))
            .push(diagram);
        page = self.fees(page);
        let label = self.field(Field::Label, "Transaction label", |d| &d.label);
        page = page
            .push(Label::new("Transaction label · Required").style(TextStyle::Strong))
            .push(label.placeholder("Private to this wallet"));
        page = self.hint(page, Some(Field::Label), theme);
        page = self.notes(page, theme);
        self.review_controls(page)
    }
    fn review_controls(&self, page: Column) -> Column {
        page.push(
            Row::new()
                .gap(GAP)
                .push(self.button("Choose signers", Act::Choose).primary())
                .push(self.button("Edit payment", Act::Edit)),
        )
        .push(
            Row::new()
                .gap(GAP)
                .push(self.button("Save draft", Act::Save))
                .push(self.button("Cancel draft", Act::Cancel)),
        )
    }

    fn notes(&mut self, mut page: Column, theme: &Theme) -> Column {
        let Some(plan) = self.plan.as_ref() else {
            return page;
        };
        let missing: Vec<_> = plan
            .diagram()
            .inputs
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.label.as_deref().is_some_and(crate::issuance::has_label))
            .map(|(i, c)| (i, c.outpoint.clone()))
            .collect();
        for (i, point) in missing {
            let title = format!("Input {} label", i + 1);
            let field = self.field(Field::Note(i), &title, |d| {
                d.notes.get(&point).map_or("", String::as_str)
            });
            page = page
                .push(Label::new(format!("{title} · Optional")))
                .push(field);
            page = self.hint(page, Some(Field::Note(i)), theme);
        }
        page
    }

    pub(super) fn fees(&self, page: Column) -> Column {
        let Some(plan) = &self.plan else {
            return page;
        };
        let fee = plan.selection().fee;
        let rate = &self.draft.rate;
        page.push(Amount::new("Fee".into(), Some(fee), ""))
            .push(Label::new(format!("Target rate {rate} sat/vB")).whole())
    }

    pub(super) fn valid_threshold(&self, signers: &[crate::Signer]) -> bool {
        let (need, total) = self.threshold;
        need > 0 && need <= total && usize::from(total) == signers.len()
    }

    pub(super) fn validate(&mut self, signers: &[crate::Signer]) {
        let Some(plan) = &self.plan else {
            return;
        };
        if let Err(problem) = plan.labelled(&self.draft.label) {
            return self.refuse(problem);
        }
        if !self.valid_threshold(signers) {
            self.error = Some(Warning {
                key: None,
                message: "Check the wallet signer threshold.",
                cause: Cause::Threshold,
            });
            return;
        }
        self.stage = Stage::Pick;
        self.checks = signers.iter().map(|s| (s.slot, Slot::new())).collect();
    }

    pub(super) fn labelled(&self) -> Option<ofw_ui::TxModel> {
        let mut model = self.plan.as_ref()?.labelled(&self.draft.label).ok()?;
        for c in &mut model.inputs {
            if c.label.as_deref().is_some_and(crate::issuance::has_label) {
                continue;
            }
            if let Some(note) = self
                .draft
                .notes
                .get(&c.outpoint)
                .filter(|n| crate::issuance::valid_label(n))
            {
                c.label = Some(note.clone());
            }
        }
        Some(model)
    }
}
