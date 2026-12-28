use super::{parse, Bip21Uri, Chain, Coin, Draft, Issuance, Problem, WalletNetwork};
use ofw_ui::wipe_string;

pub(crate) struct PaymentText(pub(crate) String);

impl Drop for PaymentText {
    fn drop(&mut self) {
        wipe_string(&mut self.0);
    }
}

impl Drop for super::Payee {
    fn drop(&mut self) {
        wipe_string(&mut self.address);
        wipe_string(&mut self.amount);
    }
}

impl Draft {
    /// Validate the replacement against live coins before reserving a receive index.
    /// Only Review keeps a change reservation.
    pub fn fresh(
        &mut self,
        index: usize,
        book: &mut Issuance,
        coins: &[Coin],
    ) -> Result<(), Problem> {
        let mut targets = self.targets(book, Some(index))?;
        let target = targets.get_mut(index).ok_or(Problem::Address(index))?;
        let amount = target.amount_sats();
        let mut issued = book.clone();
        let (owner, address) = issued.reserve(Chain::Receive)?;
        // Keep the link amount binding, but price and check dust on the new script.
        let dest = parse(address, index)?.address().clone();
        *target = Bip21Uri::new(WalletNetwork::Signet, dest, amount, None, None)
            .map_err(|_| Problem::Address(index))?;
        self.plan(&mut issued.clone(), coins, targets, &[])?;

        let p = &mut self.payees[index];
        if let Some(sats) = amount {
            wipe_string(&mut p.amount);
            p.amount = sats.to_string();
        }
        wipe_string(&mut p.address);
        p.address = address.into();
        p.owner = Some(owner);
        *book = issued;
        Ok(())
    }
}
