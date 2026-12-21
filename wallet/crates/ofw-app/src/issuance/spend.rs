use super::{AddressState, Chain, Issuance, RequestId};
use crate::send::{parse, Problem};

impl Issuance {
    pub(crate) fn reserve(&mut self, chain: Chain) -> Result<(RequestId, &'static str), Problem> {
        self.skip_paid(chain).map_err(|_| Problem::Exhausted)?;
        let row = self
            .append(chain, None, AddressState::Reserved, None, false)
            .map_err(|_| Problem::Exhausted)?;
        Ok((row.owner.ok_or(Problem::Exhausted)?, row.address))
    }
    pub(crate) fn held(&self, chain: Chain, id: RequestId) -> Option<&'static str> {
        self.get(chain, id.index)
            .filter(|a| a.state == AddressState::Reserved && a.owner == Some(id))
            .map(|a| a.address)
    }
    /// Remember a signet destination already paid by this wallet. Ignore URI metadata.
    pub fn record_payee(&mut self, address: &str) -> Result<(), Problem> {
        let uri = parse(address, 0)?;
        let dest = uri.address().to_string();
        if crate::send::own(&dest) {
            self.retired.insert(dest);
            self.retire_owned();
        }
        let script = uri.address().script_pubkey();
        self.paid.insert(script.into_bytes());
        Ok(())
    }
}

impl Issuance {
    pub(super) fn rows_mut(&mut self, chain: Chain) -> &mut Vec<super::Address> {
        match chain {
            Chain::Receive => &mut self.receive,
            Chain::Change => &mut self.change,
        }
    }
}

impl Issuance {
    pub(crate) fn record_demo(&mut self, model: &ofw_ui::TxModel, txid: &str) -> Vec<crate::Coin> {
        let mut received = Vec::new();
        let mut rows: std::collections::BTreeMap<_, _> = self
            .receive
            .iter_mut()
            .chain(&mut self.change)
            .filter(|row| row.state == AddressState::Reserved)
            .map(|row| (row.address, row))
            .collect();
        for out in &model.outputs {
            let Some(dest) = out.address.as_deref() else {
                continue;
            };
            if let Some(row) = rows.remove(dest) {
                let outpoint = format!("{txid}:{}", out.index);
                row.state = AddressState::Used;
                row.label = out.label.clone();
                row.outpoint = Some(outpoint.clone());
                received.push(incoming(outpoint, out));
            } else if let Ok(uri) = parse(dest, 0) {
                self.paid.insert(uri.address().script_pubkey().into_bytes());
            }
        }
        self.input_labels(model);
        received
    }

    fn input_labels(&mut self, model: &ofw_ui::TxModel) {
        let labels: std::collections::BTreeMap<_, _> = model
            .inputs
            .iter()
            .filter_map(|c| Some((&c.outpoint, c.label.as_ref()?)))
            .collect();
        for row in self.receive.iter_mut().chain(&mut self.change) {
            if row.state == AddressState::Disputed {
                continue;
            }
            if let Some(label) = row.outpoint.as_ref().and_then(|p| labels.get(p)) {
                row.label = Some((*label).clone());
            }
        }
    }
}

fn incoming(outpoint: String, out: &ofw_ui::TxOutput) -> crate::Coin {
    crate::Coin {
        outpoint,
        amount: out.value_sats,
        label: out.label.clone(),
        confirmations: 0,
        frozen: false,
        reuse: None,
    }
}

impl Issuance {
    pub(super) fn retire_owned(&mut self) {
        for a in self.receive.iter_mut().chain(&mut self.change) {
            if self.retired.contains(a.address) {
                a.state = a.state.max(AddressState::Used);
            }
        }
    }
    // A prior payment can name a future fixture address. Skip that index
    // only when reached, without discarding the unpaid addresses before it.
    pub(super) fn skip_paid(&mut self, chain: Chain) -> Result<(), super::IssueError> {
        while let Some(address) = super::fixture_text(chain, self.rows(chain).len()) {
            if !self.retired.contains(address) {
                break;
            }
            self.append(chain, None, AddressState::Used, None, false)?;
        }
        Ok(())
    }
}
