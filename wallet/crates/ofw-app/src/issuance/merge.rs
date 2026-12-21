use super::{Address, AddressState};
pub(super) fn merge_rows(rows: &mut Vec<Address>, previous: &[Address]) {
    for (current, old) in rows.iter_mut().zip(previous) {
        current.state = current.state.max(old.state);
        current.confirmed |= old.confirmed;
        current.reuse = current.reuse.or(old.reuse);
        if conflicts(current, old) {
            current.state = AddressState::Disputed;
        }
        if current.outpoint.is_none() {
            current.outpoint.clone_from(&old.outpoint);
        }
        if current.state == AddressState::Disputed {
            current.owner = None;
            current.request_id = None;
            current.label = None;
        } else {
            current.owner = current.owner.or(old.owner);
            current.request_id = current.request_id.or(old.request_id);
            if current.label.is_none() {
                current.label.clone_from(&old.label);
            }
        }
    }
    if rows.len() < previous.len() {
        rows.extend_from_slice(&previous[rows.len()..]);
    }
}

fn conflicts(a: &Address, b: &Address) -> bool {
    // A chain observation without local metadata makes no claim on ownership.
    matches!((a.request_id,b.request_id),(Some(left),Some(right)) if left!=right)
        || matches!((a.owner,b.owner),(Some(left),Some(right)) if left!=right)
        || a.owner.is_some() && b.request_id.is_some()
        || b.owner.is_some() && a.request_id.is_some()
}

use super::Issuance;
impl Issuance {
    // A refresh can know about new payments but lag behind local issuance.
    // Keep the original request identities and the most advanced state.
    pub(crate) fn retain_history(&mut self, previous: &Self) {
        self.last_demo = self.last_demo.into_iter().chain(previous.last_demo).min();
        self.retired.extend(previous.retired.iter().cloned());
        self.paid.extend(previous.paid.iter().cloned());
        merge_rows(&mut self.receive, &previous.receive);
        merge_rows(&mut self.change, &previous.change);
        self.retire_owned();
    }
}
