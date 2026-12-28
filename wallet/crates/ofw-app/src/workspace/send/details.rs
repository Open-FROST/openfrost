use super::*;
impl Flow {
    pub(super) fn details(&mut self) -> Column {
        let mut page = self
            .page("Payment details")
            .push(self.button("Back to review", Act::Details));
        let Some(plan) = &self.plan else {
            return page;
        };
        let model = self.labelled().unwrap_or_else(|| plan.diagram().clone());
        page = self.inputs(page, &model);
        for output in &model.outputs {
            page = self.destination(page, output);
        }
        self.fees(page)
    }
    fn inputs(&self, mut page: Column, model: &ofw_ui::TxModel) -> Column {
        for (i, input) in model.inputs.iter().enumerate() {
            let n = i + 1;
            let label = input.label.as_deref().unwrap_or("No label");
            let button = self.readers.button(
                format!("Input {n} ID"),
                "Selected outpoint",
                &input.outpoint,
            );
            page =
                page.push(heading(&format!("Input {n}")))
                    .push(Amount::new(
                        format!("Input {n} amount"),
                        input.value_sats,
                        "",
                    ))
                    .push(Row::new().gap(GAP).push(button).push(self.readers.button(
                        format!("Input {n} label"),
                        "Coin label",
                        label,
                    )));
        }
        page
    }

    fn destination(&self, mut page: Column, out: &ofw_ui::TxOutput) -> Column {
        let n = out.index + 1;
        let title = if out.is_inferred_change {
            "Change".into()
        } else {
            format!("Recipient {n}")
        };
        page = page.push(heading(&title)).push(Amount::new(
            format!("{title} amount"),
            Some(out.value_sats),
            "",
        ));
        let mut row = Row::new().gap(GAP).push(self.readers.address(
            format!("Address {n}"),
            &title,
            out.address.as_deref().unwrap_or_default(),
        ));
        if let Some(label) = &out.label {
            row = row.push(self.readers.button(
                format!("Label {n}"),
                format!("{title} label"),
                label,
            ));
        }
        page.push(row)
    }
}
