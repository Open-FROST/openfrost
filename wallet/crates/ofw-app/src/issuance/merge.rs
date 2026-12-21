use super::{Address, AddressState};
pub(super) fn merge_rows(rows: &mut Vec<Address>, previous: &[Address]) {
    for (current, old) in rows.iter_mut().zip(previous) {
        current.state = current.state.max(old.state);
        current.confirmed |= old.confirmed;
        current.reuse = current.reuse.or(old.reuse);
        if matches!((current.request_id,old.request_id),(Some(a),Some(b)) if a!=b) {
            current.state = AddressState::Disputed;
        }
        if current.owner != old.owner && (current.owner.is_some() || old.owner.is_some()) {
            current.state = AddressState::Disputed;
        }
        if current.state == AddressState::Disputed {
            current.request_id = None;
            current.label = None;
        } else {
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
