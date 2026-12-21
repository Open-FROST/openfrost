use super::{AddressState, Chain, Issuance, RequestId};
use crate::send::{parse, Problem};

impl Issuance {
    pub(crate) fn reserve(&mut self, chain: Chain) -> Result<(RequestId, &'static str), Problem> {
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
        let script = parse(address, 0)?.address().script_pubkey();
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
