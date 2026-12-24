//! Keep the output index visible even when the middle of the txid is elided.
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled, LayoutCx,
    NodeId, PaintCx, Point, Rect, Role, Size, States, TextInfo, TextStyle, Widget,
};
const STYLE: TextStyle = TextStyle::Mono;
const TXID: usize = 64;

pub(crate) struct Outpoint {
    id: NodeId,
    value: String,
    cells: Vec<Rect>,
    ellipsis: Option<Rect>,
    size: Size,
}

fn valid(raw: &str) -> bool {
    raw.split_once(':').is_some_and(|(txid, index)| {
        txid.len() == TXID
            && txid.bytes().all(|b| b.is_ascii_hexdigit())
            && index.parse::<u32>().is_ok_and(|n| n.to_string() == index)
    })
}

// Keep malformed identifiers distinct so a refresh cannot reuse their controls.
pub(crate) fn normalize(raw: &mut str) {
    if valid(raw) {
        raw.make_ascii_lowercase();
    }
}

pub(crate) fn validated(raw: &str) -> &str {
    if valid(raw) {
        raw
    } else {
        "Invalid outpoint"
    }
}

impl Outpoint {
    pub fn new(raw: &str) -> Self {
        let value = validated(raw);
        Self {
            id: NodeId::next(),
            value: value.into(),
            cells: vec![],
            ellipsis: None,
            size: Size::ZERO,
        }
    }

    fn visible_ends(&self, slots: usize) -> (usize, usize) {
        if slots >= self.value.len() {
            return (self.value.len(), 0);
        }
        let room = slots.saturating_sub(1);
        let suffix = (room / 2)
            .max(self.value.len().saturating_sub(TXID))
            .min(room);
        (room - suffix, suffix)
    }
}

impl Widget for Outpoint {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        let mut cell = cx.measure_line("…", STYLE);
        for i in 0..self.value.len() {
            cell.w = cell.w.max(cx.measure_line(&self.value[i..i + 1], STYLE).w);
        }
        let slots = (max.w / cell.w).floor() as usize;
        let (first, last) = self.visible_ends(slots);
        self.size = Size::new(max.w, cell.h.min(max.h));
        self.ellipsis = None;
        self.cells.clear();
        let mut x = 0.0;
        for i in 0..self.value.len() {
            if i >= first && i < self.value.len() - last {
                let point = Point::new(first as f32 * cell.w, 0.0);
                self.cells.push(Rect::from_origin_size(point, Size::ZERO));
                self.ellipsis =
                    (slots > 0 && max.h >= cell.h).then(|| Rect::from_origin_size(point, cell));
                x = point.x + cell.w;
            } else {
                self.cells.push(Rect::new(x, 0.0, cell.w, cell.h));
                x += cell.w;
            }
        }
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        for (i, cell) in self.cells.iter().enumerate() {
            if !cell.is_empty() && cx.shows_whole(*cell) {
                cx.draw_text(&self.value[i..i + 1], cell.origin(), STYLE, cx.theme().ink);
            }
        }
        if let Some(at) = self.ellipsis.filter(|r| cx.shows_whole(*r)) {
            cx.draw_text("…", at.origin(), STYLE, cx.theme().muted_text);
        }
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::Text,
            "Selected outpoint",
            b.bounds(self.size),
        );
        node.states.insert(States::READ_ONLY);
        node.value = Some(A11yValue::Text(self.value.clone().into()));
        node.text = Some(TextInfo {
            value: self.value.clone(),
            char_bounds: self.cells.iter().map(|r| r.translate(b.origin())).collect(),
            ..TextInfo::default()
        });
        Some(b.add_leaf(node))
    }
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![]
    }
}

#[test]
fn elision_needs_a_whole_cell() {
    let mut app = ofw_ui::App::new(Box::new(Outpoint::new("invalid")), ofw_ui::Theme::light());
    app.resize(Size::new(1.0, 60.0), 1.0);
    let item = (app.root() as &dyn std::any::Any)
        .downcast_ref::<Outpoint>()
        .unwrap();
    assert!(item.ellipsis.is_none());
}
