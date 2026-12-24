use super::Draft;
use ofw_ui::NodeId;

/// Tells one recipient or draft from the others while their positions change.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ItemId(NodeId);

impl Default for ItemId {
    fn default() -> Self {
        Self(NodeId::next())
    }
}

impl Draft {
    pub(crate) fn position(&self, recipient: ItemId) -> Option<usize> {
        self.payees.iter().position(|p| p.id == recipient)
    }

    pub(crate) fn has_content(&self) -> bool {
        self.payees
            .iter()
            .any(|p| !p.address.is_empty() || !p.amount.is_empty())
            || self.change.is_some()
            || self.picks.is_some()
            || !self.label.is_empty()
            || self.notes.values().any(|note| !note.is_empty())
            || self.rate != Self::default().rate
    }
}
