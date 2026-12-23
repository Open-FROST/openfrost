//! Full label inspection keeps the display filter and accessible escapes in sync.
use crate::access_escape::{continues_label, A11yText, LabelPiece};
use crate::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled, LayoutCx,
    NodeId, PaintCx, Point, Role, Size, TextStyle, Widget,
};
use ofw_font::display_safe_chars;

const PAGE: usize = 1000;
// A non-ASCII mark occupies at least two bytes and its token at most ten.
const MAX_GROUP_BYTES: usize = PAGE / 6;
const STYLE: TextStyle = TextStyle::Mono;

/// One page of a wallet label. Each escape token or code point stays together.
pub struct LabelPage {
    id: NodeId,
    title: &'static str,
    pieces: Vec<LabelPiece>,
    value: A11yText,
    lines: Vec<String>,
    size: Size,
    step: f32,
    pages: usize,
}

impl LabelPage {
    /// Show the requested zero-based page of escaped text or original code points.
    /// An out-of-range page is empty. Page limits count the escaped scalars.
    pub fn new(raw: &str, points: bool, index: usize) -> Self {
        let title = if points {
            "Code points"
        } else {
            "Sanitized text"
        };
        let mut result = Self {
            id: NodeId::next(),
            title,
            pieces: vec![],
            value: A11yText::default(),
            lines: vec![],
            size: Size::ZERO,
            step: 0.0,
            pages: 1,
        };
        result.fill(raw, points, index);
        result
    }

    fn fill(&mut self, raw: &str, points: bool, index: usize) {
        let mut source = raw.chars().zip(display_safe_chars(raw)).peekable();
        let mut piece = LabelPiece::default();
        let mut count = 0;
        while let Some((c, shown)) = source.next() {
            if points {
                piece.text = format!("U+{:04X}", u32::from(c));
            } else {
                piece.push(c, shown);
                if source
                    .peek()
                    .is_some_and(|&(_, next)| continues_label(next))
                    && piece.text.len() < MAX_GROUP_BYTES
                {
                    continue;
                }
            }
            count = self.append(&mut piece, index, count, points);
            piece.clear();
        }
    }

    fn append(
        &mut self,
        piece: &mut LabelPiece,
        index: usize,
        mut count: usize,
        points: bool,
    ) -> usize {
        let length = piece.text.chars().map(reserved_chars).sum::<usize>();
        if count + length + usize::from(points && count != 0) > PAGE {
            self.pages += 1;
            count = 0;
        }
        let gap = points && count != 0;
        if self.pages - 1 == index {
            if gap {
                piece.text.insert(0, ' ');
            }
            self.pieces.push(piece.clone());
        }
        count + length + usize::from(gap)
    }

    /// Number of pages including the initial page of an empty label.
    pub fn pages(&self) -> usize {
        self.pages
    }
}

impl Widget for LabelPage {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.lines.clear();
        self.step = cx.line_height(STYLE);
        let mut line = String::new();
        let mut width = 0.0;
        let pieces = fit(&self.pieces, cx, max.w);
        for piece in &pieces {
            let piece = &piece.text;
            let w = cx.measure_line(piece, STYLE).w;
            if width + w > max.w && !line.is_empty() {
                self.lines.push(std::mem::take(&mut line));
                width = 0.0;
            }
            line.push_str(piece);
            width += w;
        }
        self.lines.push(line);
        self.value = LabelPiece::page(&pieces);
        self.size = Size::new(max.w, (self.lines.len() as f32 * self.step).min(max.h));
        self.size
    }
    fn paint(&self, cx: &mut PaintCx) {
        for (i, line) in self.lines.iter().enumerate() {
            cx.draw_text(
                line,
                Point::new(0.0, i as f32 * self.step),
                STYLE,
                cx.theme().ink,
            );
        }
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.id, Role::Text, self.title, b.bounds(self.size));
        node.value = Some(A11yValue::Text(self.value.clone()));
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

// Reserve room for each mark to be escaped on a narrower reflow.
fn reserved_chars(c: char) -> usize {
    if continues_label(c) {
        LabelPiece::escaped_mark(c).text.len()
    } else {
        1
    }
}

// Keep the original base or escaped token together. A long continuation
// can span many lines, so spell out its scalars instead of clipping it.
fn fit(pieces: &[LabelPiece], cx: &LayoutCx, width: f32) -> Vec<LabelPiece> {
    let mut shown = Vec::new();
    for piece in pieces {
        let Some(start) = piece.text.find(continues_label) else {
            shown.push(piece.clone());
            continue;
        };
        if start != 0 && cx.measure_line(&piece.text, STYLE).w <= width {
            shown.push(piece.clone());
        } else {
            if start != 0 {
                let mut base = piece.clone();
                base.text.truncate(start);
                shown.push(base);
            }
            shown.extend(piece.text[start..].chars().map(LabelPiece::escaped_mark));
        }
    }
    shown
}
