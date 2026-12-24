use super::*;

// A part of the page that keeps one ID while it stands for the same thing.
// Every page has its own title.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Part {
    Button(Act),
    Heading(&'static str),
    Diagram,
}

impl Flow {
    pub(super) fn id(&mut self, part: Part) -> NodeId {
        *self.ids.entry(part).or_insert_with(NodeId::next)
    }

    pub(super) fn heading(&mut self, title: &'static str) -> Marker {
        Marker::heading(self.id(Part::Heading(title)), title)
    }

    pub(super) fn diagram(&mut self, model: ofw_ui::TxModel) -> TxDiagram {
        TxDiagram::new(model).with_id(self.id(Part::Diagram))
    }

    // A review never changes its plan. Move the diagram into the next render
    // so a new warning keeps its page and scroll position.
    pub(super) fn retain_diagram(&mut self, root: &mut dyn Widget) {
        self.diagram = None;
        if self.detail || self.stage != Stage::Review {
            return;
        }
        let (Some(&id), Some(plan)) = (self.ids.get(&Part::Diagram), &self.plan) else {
            return;
        };
        if let Some(live) = crate::receive::find::<TxDiagram>(root, id) {
            let spare = TxDiagram::new(plan.diagram().clone());
            self.diagram = Some(std::mem::replace(live, spare));
        }
    }
}

impl Workspace {
    // The pane holds the scroll position. Without a press, put the new
    // contents of the same page into the pane that is already there.
    pub(super) fn place_send(&mut self, page: Column, pressed: bool) {
        let first = |page: &dyn Widget| stops(page).first().copied();
        if !pressed && first(self.layer.background()) == first(&page) {
            if let Some(shown) = child::<Column>(self.layer.background_mut()) {
                *shown = page;
                return;
            }
        }
        let pane = ScrollPane::intrinsic(page)
            .reveal_groups()
            .overlapping_pages();
        self.layer = MenuLayer::new(pane);
    }
}
