//! Narrow cards keep the warning readable even when the card cannot show it.

use super::diagram::{model, node_bounds};
use ofw_ui::{App, Size, Theme, TxDiagram};

const HEIGHT: f32 = 4096.0;
const TOKEN_COUNT: usize = 21;

fn narrow(width: f32, warning: &str, scale: f32) -> App {
    let tx = TxDiagram::new(model(1, 1, &[warning]));
    let mut app = App::new(Box::new(tx), Theme::light().with_text_scale(scale));
    app.resize(Size::new(width, HEIGHT), 1.0);
    app.a11y_snapshot().validate().unwrap();
    app
}

#[test]
fn narrow_cards_without_inner_space_keep_only_the_warning_text() {
    for width in [24.0, 30.0, 40.0] {
        let app = narrow(width, &"[".repeat(TOKEN_COUNT), 1.0);
        let snap = app.a11y_snapshot();
        let node = snap
            .nodes
            .iter()
            .find(|n| n.name == "Transaction warning")
            .unwrap();
        let info = node.text.as_ref().unwrap();
        assert_eq!(info.value, "[U+005B]".repeat(TOKEN_COUNT));
        assert_eq!(info.char_bounds.len(), info.scalar_len());
        assert!(
            info.char_bounds.iter().all(|r| r.is_empty()),
            "width {width}"
        );
        assert!(node.bounds.is_empty());
    }
}

#[test]
fn narrow_cards_clip_warning_cells_to_the_inner_width() {
    let app = narrow(42.0, &"W".repeat(170), 2.0);
    let snap = app.a11y_snapshot();
    let node = snap
        .nodes
        .iter()
        .find(|n| n.name == "Transaction warning")
        .unwrap();
    let cells = &node.text.as_ref().unwrap().char_bounds;
    assert!(!cells[0].is_empty());
    assert!(cells
        .iter()
        .all(|r| r.is_empty() || r.right() <= node.bounds.right()));
}

#[test]
fn narrow_cards_keep_warning_ink_inside_the_border() {
    const BORDER: u32 = 2;
    for width in [30.0, 41.0, 46.0] {
        let mut app = narrow(width, &"W".repeat(170), 2.0);
        let card = node_bounds(&app, "Transaction").unwrap();
        let canvas = app.render();
        let start = card.right().ceil() as u32 + BORDER;
        for y in card.y.ceil() as u32..(card.bottom() as u32).min(canvas.height()) {
            let clear = (start..canvas.width()).all(|x| canvas.pixel(x, y) == canvas.pixel(0, y));
            assert!(clear, "ink outside {card:?} at y={y}");
        }
    }
}

#[test]
fn narrow_cards_do_not_leak_the_warning_into_the_margin() {
    // A one-letter line still exceeds the available width at this scale.
    for width in [30.0, 41.0, 46.0] {
        let margin = |letter: &str| {
            let mut app = narrow(width, &letter.repeat(170), 2.0);
            let right = node_bounds(&app, "Transaction").unwrap().right() as usize;
            let canvas = app.render();
            canvas
                .pixels()
                .chunks(canvas.width() as usize)
                .flat_map(|row| row[right..].iter().copied())
                .collect::<Vec<_>>()
        };
        assert!(margin("W") == margin("M"), "width {width}");
    }
}

#[test]
fn no_warning_pager_without_room_for_its_label() {
    use ofw_ui::{A11yAction, A11yResult};

    let tx = TxDiagram::new(model(1, 1, &["one", "two", "three", "four", "five"]));
    let (mut app, _) = super::diagram::diagram_app(tx, Theme::light(), super::FLOW);
    let (id, _) = super::pager_nodes(&app)[0];
    for width in [24.0, 30.0, 40.0] {
        app.resize(Size::new(width, HEIGHT), 1.0);
        app.a11y_snapshot().validate().unwrap();
        assert!(super::pager_nodes(&app).is_empty(), "width {width}");
        assert_ne!(
            app.perform_a11y(id, A11yAction::Press, None).0,
            A11yResult::Handled
        );
        assert_eq!(super::diagram::page_of(&app), 0);
    }
    app.resize(super::FLOW, 1.0);
    let (id, rect) = super::pager_nodes(&app)[0];
    assert!(!rect.is_empty());
    assert_eq!(
        app.perform_a11y(id, A11yAction::Press, None).0,
        A11yResult::Handled
    );
    assert_eq!(super::diagram::page_of(&app), 1);
}

#[test]
fn zero_width_side_boxes_have_no_pager_actions() {
    let tx = TxDiagram::new(model(33, 33, &[]));
    let (mut app, _) = super::diagram::diagram_app(tx, Theme::light(), Size::new(24.0, HEIGHT));
    assert!(super::pager_nodes(&app).is_empty());
    app.resize(super::FLOW, 1.0);
    let pagers = super::pager_nodes(&app);
    assert_eq!(pagers.len(), 2);
    assert!(pagers.iter().all(|(_, rect)| !rect.is_empty()));
}
