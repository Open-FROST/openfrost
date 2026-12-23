use super::*;

// Row numbers change when coins are reordered. Give each action its own
// identity so a retained opener still targets the same outpoint.
pub(super) struct Controls {
    pub done: NodeId,
    pub auto: NodeId,
    pub rows: Vec<RowIds>,
}

pub(super) struct RowIds {
    pub pick: NodeId,
    pub outpoint: NodeId,
    pub label: NodeId,
    pub unfreeze: NodeId,
}

impl RowIds {
    fn new() -> Self {
        Self {
            pick: NodeId::next(),
            outpoint: NodeId::next(),
            label: NodeId::next(),
            unfreeze: NodeId::next(),
        }
    }
}

impl Controls {
    pub fn new(coins: &Records<Output>) -> Self {
        Self {
            done: NodeId::next(),
            auto: NodeId::next(),
            rows: coins.rows.iter().map(|_| RowIds::new()).collect(),
        }
    }

    fn contains(&self, id: NodeId) -> bool {
        self.done == id
            || self.auto == id
            || self
                .rows
                .iter()
                .any(|row| [row.pick, row.outpoint, row.label, row.unfreeze].contains(&id))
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
                    self.keep_actions(&mut ids, before, row);
                    reading |= focus == Some(ids.outpoint)
                        || (focus == Some(ids.label) && before.coin.label == row.coin.label);
                    ids
                }
                None => RowIds::new(),
            };
            controls.rows.push(ids);
        }
        self.next.set(focus.filter(|id| controls.contains(*id)));
        self.controls = Some(controls);
        reading
    }

    fn keep_actions(&self, ids: &mut RowIds, before: &Output, now: &Output) {
        if before.frozen.get() != now.frozen.get() {
            // Removing a selected coin is still safe after it freezes.
            if !self.selected(&now.coin) {
                ids.pick = NodeId::next();
            }
            ids.unfreeze = NodeId::next();
        }
    }
}
