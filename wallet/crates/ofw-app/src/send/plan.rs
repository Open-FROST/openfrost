use super::{fund::point, parse, Problem};
use crate::{Coin, Issuance};
use ofw_select::Selection;
use ofw_ui::widgets::tx_diagram::{TxInput, TxModel, TxOutput};
use ofw_wallet::Bip21Uri;
use std::collections::BTreeMap;

/// One validated selection and its matching diagram. Change is already reserved.
pub struct Plan {
    selection: Selection,
    change: Option<&'static str>,
    reuse: bool,
    model: TxModel,
}

impl Plan {
    /// The exact inputs, outputs, weight and fee.
    pub fn selection(&self) -> &Selection {
        &self.selection
    }
    /// The reserved destination when the draft returns change.
    pub fn change(&self) -> Option<&'static str> {
        self.change
    }
    /// An external destination was paid before or appears more than once.
    pub fn reuse(&self) -> bool {
        self.reuse
    }
    /// The review before a label is applied.
    pub fn diagram(&self) -> &TxModel {
        &self.model
    }

    /// Give every payment the transaction label and mark change separately.
    pub fn labelled(&self, label: &str) -> Result<TxModel, Problem> {
        crate::issuance::check_label(label).map_err(|e| match e {
            crate::IssueError::PrivateKeyRefused => Problem::PrivateKeyRefused,
            _ => Problem::Label,
        })?;
        let mut model = self.model.clone();
        for output in &mut model.outputs {
            output.label = Some(if output.is_inferred_change {
                format!("Change: {label}")
            } else {
                label.into()
            });
        }
        Ok(model)
    }

    pub(super) fn build(
        book: &Issuance,
        coins: &[Coin],
        mut targets: Vec<Bip21Uri>,
        selection: Selection,
        change: Option<&'static str>,
        reuse: bool,
    ) -> Result<Self, Problem> {
        if let Some(address) = change {
            targets.push(parse(address, targets.len())?);
        }
        const VERSION: i32 = 2;
        let model = TxModel {
            version: VERSION,
            lock_time: 0,
            rbf_signaled: false,
            weight_wu: Some(selection.weight),
            inputs: inputs(book, coins, &selection)?,
            outputs: outputs(&targets, &selection),
            warnings: warnings(&selection, reuse),
        };
        Ok(Self {
            model,
            selection,
            change,
            reuse,
        })
    }
}

fn inputs(book: &Issuance, coins: &[Coin], selection: &Selection) -> Result<Vec<TxInput>, Problem> {
    let mut source = BTreeMap::new();
    for coin in coins {
        source.insert(point(&coin.outpoint)?, coin);
    }
    let addresses: BTreeMap<_, _> = book
        .addresses()
        .filter_map(|a| Some((point(a.outpoint.as_deref()?).ok()?, a.address)))
        .collect();
    selection
        .coins
        .iter()
        .map(|input| {
            let coin = source.get(&input.outpoint).ok_or(Problem::Coin)?;
            Ok(TxInput {
                outpoint: coin.outpoint.clone(),
                value_sats: Some(input.value),
                address_or_script: addresses
                    .get(&input.outpoint)
                    .copied()
                    .unwrap_or("Unknown input address")
                    .into(),
                label: coin.label.clone(),
                sequence: u32::MAX,
                sighash_type: None,
            })
        })
        .collect()
}

fn outputs(targets: &[Bip21Uri], selection: &Selection) -> Vec<TxOutput> {
    targets
        .iter()
        .zip(&selection.outputs)
        .enumerate()
        .map(|(index, (uri, out))| TxOutput {
            index,
            value_sats: out.value,
            address: Some(uri.address().to_string()),
            script_hex: uri.address().script_pubkey().to_hex_string(),
            is_inferred_change: out.is_change,
            label: None,
        })
        .collect()
}

fn warnings(selection: &Selection, reuse: bool) -> Vec<String> {
    let mut list = Vec::new();
    if reuse {
        list.push("A recipient address is reused.".into());
    }
    if selection.flags.high_fee {
        list.push("High fee for this payment.".into());
    }
    if selection.flags.dropped_change {
        list.push("Small change added to the fee.".into());
    }
    if selection.coins.iter().any(|c| !c.confirmed) {
        list.push("An input is unconfirmed.".into());
    }
    list
}
