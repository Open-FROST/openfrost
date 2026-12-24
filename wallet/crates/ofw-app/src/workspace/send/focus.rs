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

    // A removed recipient or draft takes the IDs of its buttons with it.
    pub(super) fn retire_ids(&mut self) {
        let (payees, saved) = (&self.draft.payees, &self.saved);
        self.ids.retain(|part, _| match part {
            Part::Button(Act::Remove(id) | Act::Fresh(id)) => payees.iter().any(|p| p.id == *id),
            Part::Button(Act::Resume(id)) => saved.iter().any(|d| d.id == *id),
            _ => true,
        });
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

    // The one rule for focus. Every page starts with its heading.
    // Return None to leave focus where it is.
    pub(super) fn send_focus(
        &self,
        pressed: bool,
        held: Option<NodeId>,
        warned: Option<NodeId>,
    ) -> Option<NodeId> {
        let stops = stops(self.layer.background());
        let heading = stops.first().copied();
        let kept = held.filter(|id| stops.contains(id));
        if !pressed {
            // A lost stop must not hand the next Enter to a command.
            return heading.filter(|_| held.is_some() && kept.is_none());
        }
        let general = self.flow.error.as_ref().is_some_and(|w| w.key.is_none());
        // A press that worked names its next stop, even beside a warning.
        warned
            .or(self.flow.next.take())
            .or(kept.filter(|_| !general))
            .or(heading)
    }
}
