use super::*;

// Row numbers change when coins are reordered. Give each action its own
// identity so a retained opener still targets the same outpoint.
pub(super) struct Controls {
    pub rows: Vec<RowIds>,
}

pub(super) struct RowIds {
    pub pick: NodeId,
    pub unfreeze_and_pick: NodeId,
    pub outpoint: NodeId,
    pub label: NodeId,
    pub unfreeze: NodeId,
}

impl RowIds {
    fn new() -> Self {
        Self {
            pick: NodeId::next(),
            unfreeze_and_pick: NodeId::next(),
            outpoint: NodeId::next(),
            label: NodeId::next(),
            unfreeze: NodeId::next(),
        }
    }
}

impl RowIds {
    // An old press must never unfreeze a coin that froze again.
    fn follow_freeze(&mut self, before: &Output, now: &Output) {
        if before.frozen.get() != now.frozen.get() {
            self.unfreeze = NodeId::next();
            self.unfreeze_and_pick = NodeId::next();
        }
    }
}

impl Controls {
    pub fn new(coins: &Records<Output>) -> Self {
        Self {
            rows: coins.rows.iter().map(|_| RowIds::new()).collect(),
        }
    }
}

impl Flow {
    pub(super) fn refresh_coins(
        &mut self,
        old: &Records<Output>,
        coins: &Records<Output>,
        focus: Option<NodeId>,
    ) -> bool {
        let Some(mut controls) = self.controls.take() else {
            return false;
        };
        let mut previous = BTreeMap::new();
        for (row, ids) in old.rows.iter().zip(controls.rows.drain(..)) {
            previous.insert(&row.coin.outpoint, (row, ids));
        }
        let mut reading = false;
        for row in &coins.rows {
            let ids = match previous.remove(&row.coin.outpoint) {
                Some((before, mut ids)) => {
                    ids.follow_freeze(before, row);
                    reading |= focus == Some(ids.outpoint)
                        || (focus == Some(ids.label) && before.coin.label == row.coin.label);
                    ids
                }
                None => RowIds::new(),
            };
            controls.rows.push(ids);
        }
        self.controls = Some(controls);
        reading
    }
}
