#![forbid(unsafe_code)]

//! One page model drives the diagram's paint, its pointer pagers and its `Linear details`. Each
//! entry of a list that pages shows on exactly one page, and each pager names the page it paints.

#[path = "tx_support/diagram.rs"]
mod diagram;

use std::any::Any;
use std::collections::BTreeMap;

use diagram::{
    click, detail_entries, diagram_app, frame, model, node_bounds, page_of, press, FLOW,
};
use ofw_ui::{
    A11yAction, A11yResult, App, Event, Key, NodeId, Point, Rect, Size, Theme, TxDiagram,
    MIN_TARGET_SIZE,
};

#[test]
fn every_entry_shows_on_exactly_one_page_of_paint_and_details() {
    let (mut app, _) = diagram_app(TxDiagram::new(model(33, 64, &[])), Theme::light(), FLOW);
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for page in 0..3 {
        assert_eq!(page_of(&app), page);
        let entries = detail_entries(&app);
        for (i, (name, rect)) in entries.iter().enumerate() {
            *seen.entry(name.clone()).or_insert(0) += 1;
            let shared = entries[i + 1..].iter().any(|(_, r)| r == rect);
            assert!(!shared, "page {page}: {name} shares its bounds");
        }
        let more = node_bounds(&app, "Additional entries").expect("pager node");
        let id = app
            .a11y_snapshot()
            .nodes
            .iter()
            .find(|n| n.name == "Additional entries")
            .unwrap()
            .id;
        assert!(more.w > 0.0);
        assert_eq!(
            app.perform_a11y(id, A11yAction::Press, None).0,
            A11yResult::Handled
        );
    }
    assert_eq!(page_of(&app), 0, "the pager node turns the visual page");
    assert_eq!(seen.len(), 33 + 64);
    assert!(seen.values().all(|&n| n == 1), "an entry repeats: {seen:?}");
}

/// `last_input_column` renders the input column of a 33-input, 64-output diagram on its last
/// page, where the inputs ran out. Each input's outpoint starts with `prefix`.
fn last_input_column(prefix: &str) -> Vec<u32> {
    let mut tx = model(33, 64, &[]);
    for (i, inp) in tx.inputs.iter_mut().enumerate() {
        inp.outpoint = format!("{prefix}:{i}");
    }
    let (mut app, _) = diagram_app(TxDiagram::new(tx), Theme::light(), FLOW);
    let inputs = node_bounds(&app, "Inputs").unwrap();
    press(&mut app, Key::Right);
    press(&mut app, Key::Right);
    assert_eq!(page_of(&app), 2);
    assert!(detail_entries(&app)
        .iter()
        .all(|(n, _)| !n.starts_with("Input ")));
    let px = frame(&mut app);
    let w = app.render().width() as usize;
    let (x0, x1) = (inputs.x.ceil() as usize, inputs.right().floor() as usize);
    px.chunks(w).flat_map(|row| row[x0..x1].to_vec()).collect()
}

#[test]
fn an_exhausted_side_paints_no_earlier_entries_again() {
    // Every earlier input differs between the two runs, so any input the last page paints again
    // changes its pixels.
    assert!(
        last_input_column("aa") == last_input_column("bb"),
        "the last page repaints earlier inputs"
    );
}

fn fifth_warning_frames(linear: bool, by_pointer: bool) -> (Vec<u32>, Vec<u32>) {
    let mut frames = Vec::new();
    for fifth in ["Fifth warning alpha", "Fifth warning omega"] {
        let warns = ["One", "Two", "Three", "Four", fifth];
        let diagram = TxDiagram::new(model(1, 1, &warns)).force_linear(linear);
        let (mut app, _) = diagram_app(diagram, Theme::light(), Size::new(760.0, 600.0));
        if by_pointer {
            let pager = node_bounds(&app, "Additional entries").expect("warning pager");
            click(
                &mut app,
                Point::new(pager.x + pager.w * 0.5, pager.y + pager.h * 0.5),
            );
        } else {
            press(&mut app, Key::Right);
        }
        assert_eq!(page_of(&app), 1, "linear {linear}, pointer {by_pointer}");
        frames.push(frame(&mut app));
    }
    let omega = frames.pop().unwrap();
    (frames.pop().unwrap(), omega)
}

#[test]
fn warnings_past_the_fourth_come_into_view_by_key_and_pointer() {
    for linear in [false, true] {
        for by_pointer in [false, true] {
            let (alpha, omega) = fifth_warning_frames(linear, by_pointer);
            assert!(alpha != omega, "the fifth warning never painted");
        }
    }
}

/// `gap_is_blank` reports whether the rows between the inputs pager and the transaction card
/// hold no ink, so no pager line ran past its box.
fn gap_is_blank(app: &mut App) -> bool {
    let pager = node_bounds(app, "Additional entries").unwrap();
    let card = node_bounds(app, "Transaction").unwrap();
    let canvas = app.render();
    let (x0, x1) = (pager.x.ceil() as u32 + 1, pager.right().floor() as u32 - 1);
    let (y0, y1) = (pager.bottom().ceil() as u32 + 2, card.y.floor() as u32 - 1);
    let px: Vec<u32> = (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .map(|(x, y)| canvas.pixel(x, y))
        .collect();
    px.windows(2).all(|p| p[0] == p[1])
}

#[test]
fn pager_box_measures_the_page_label_it_paints() {
    let diagram = TxDiagram::new(model(280, 1, &[])).force_linear(true);
    let theme = Theme::light().with_text_scale(2.0);
    let (mut app, _) = diagram_app(diagram, theme, Size::new(600.0, 900.0));
    for _ in 0..9 {
        press(&mut app, Key::Right);
    }
    assert_eq!(page_of(&app), 9);
    for width in (260..=600).step_by(2) {
        app.resize(Size::new(width as f32, 900.0), 1.0);
        assert!(
            gap_is_blank(&mut app),
            "width {width}: the page label left its box"
        );
    }
}

#[test]
fn a_pager_cut_by_the_diagram_edge_takes_no_click_past_the_edge() {
    let size = Size::new(760.0, 220.0);
    let (mut app, _) = diagram_app(TxDiagram::new(model(40, 1, &[])), Theme::light(), size);
    press(&mut app, Key::End);
    let pager = node_bounds(&app, "Additional entries").unwrap();
    let drop = size.h - pager.h * 0.5 - pager.y;
    let _ = app.handle(Event::Scroll {
        dx: 0.0,
        dy: -drop,
        at: Point::new(size.w * 0.5, size.h * 0.5),
    });
    let pager = node_bounds(&app, "Additional entries").unwrap();
    assert!(pager.y < size.h && pager.bottom() > size.h + 4.0);
    click(&mut app, Point::new(pager.x + pager.w * 0.5, size.h + 2.0));
    assert_eq!(page_of(&app), 0, "a click past the edge turned the page");
    click(&mut app, Point::new(pager.x + pager.w * 0.5, size.h - 2.0));
    assert_eq!(page_of(&app), 1, "a click on the shown part turns the page");
}

/// `shows_ink` reports whether any row of `rect` the window shows holds text ink, inside the box
/// padding so that the border and corners don't count.
fn shows_ink(app: &mut App, rect: Rect) -> bool {
    let canvas = app.render();
    let (x0, x1) = (
        (rect.x + 8.0).ceil() as u32,
        (rect.right() - 8.0).floor() as u32,
    );
    let (y0, y1) = (
        rect.y.max(0.0).ceil() as u32,
        (rect.bottom() - 1.0).floor() as u32,
    );
    (y0..y1).any(|y| (x0..x1).any(|x| canvas.pixel(x, y) != canvas.pixel(x0, y)))
}

#[test]
fn a_pager_cut_by_the_top_edge_still_paints_its_shown_label_line() {
    let size = Size::new(200.0, 220.0);
    let theme = Theme::light().with_text_scale(2.0);
    let (mut app, _) = diagram_app(TxDiagram::new(model(33, 1, &[])), theme, size);
    let pager = node_bounds(&app, "Additional entries").unwrap();
    // The top 55 percent of the pager, its title and first label line, go above the top edge,
    // while the last label line still shows whole.
    let _ = app.handle(Event::Scroll {
        dx: 0.0,
        dy: pager.y + pager.h * 0.55,
        at: Point::new(size.w * 0.5, size.h * 0.5),
    });
    let pager = node_bounds(&app, "Additional entries").unwrap();
    assert!(
        pager.y < 0.0 && pager.bottom() > 0.0,
        "the pager left the edge: {pager:?}"
    );
    assert!(
        shows_ink(&mut app, pager),
        "the shown part of the pager is blank"
    );
}

fn pager_nodes(app: &App) -> Vec<(NodeId, Rect)> {
    let snap = app.a11y_snapshot();
    let pagers = snap.nodes.iter().filter(|n| n.name == "Additional entries");
    pagers.map(|n| (n.id, n.bounds)).collect()
}

#[test]
fn every_painted_pager_has_its_own_press_target() {
    let warns = ["One", "Two", "Three", "Four", "Five"];
    let diagram = TxDiagram::new(model(33, 33, &warns)).force_linear(true);
    let (mut app, _) = diagram_app(diagram, Theme::light(), FLOW);
    press(&mut app, Key::End);
    for turn in 1..=3 {
        let pagers = pager_nodes(&app);
        assert_eq!(
            pagers.len(),
            3,
            "the inputs, outputs and warnings each page"
        );
        let (id, _) = pagers[turn - 1];
        assert_eq!(
            app.perform_a11y(id, A11yAction::Press, None).0,
            A11yResult::Handled
        );
        assert_eq!(page_of(&app), turn % 2, "pager {turn} turned no page");
    }
}

#[test]
fn each_pager_keeps_its_node_when_another_side_starts_paging() {
    let warns = ["One", "Two", "Three", "Four", "Five"];
    let diagram = TxDiagram::new(model(32, 33, &warns)).force_linear(true);
    let (mut app, _) = diagram_app(diagram, Theme::light(), FLOW);
    let ids = |app: &App| -> Vec<NodeId> { pager_nodes(app).iter().map(|p| p.0).collect() };
    let before = ids(&app);
    assert_eq!(before.len(), 2, "the outputs and warnings page");
    let _ = app.update_root(|r, _| {
        let tx = (r as &mut dyn Any).downcast_mut::<TxDiagram>().unwrap();
        tx.set_model(model(33, 33, &warns));
    });
    let after = ids(&app);
    assert_eq!(after.len(), 3, "the inputs, outputs and warnings page");
    assert_eq!(
        after[1..],
        before[..],
        "a pager's node moved to another control"
    );
}

#[test]
fn the_warning_pager_is_at_least_the_minimum_target_high() {
    for linear in [false, true] {
        let warns = ["One", "Two", "Three", "Four", "Five"];
        let diagram = TxDiagram::new(model(1, 1, &warns)).force_linear(linear);
        let (app, _) = diagram_app(diagram, Theme::light(), Size::new(760.0, 600.0));
        let pager = node_bounds(&app, "Additional entries").unwrap();
        assert!(pager.h >= MIN_TARGET_SIZE, "linear {linear}: {pager:?}");
    }
}

#[test]
fn a_collapsed_diagram_keeps_its_page() {
    let (mut app, _) = diagram_app(TxDiagram::new(model(64, 1, &[])), Theme::light(), FLOW);
    press(&mut app, Key::Right);
    press(&mut app, Key::Right);
    assert_eq!(page_of(&app), 2);
    for collapsed in [Size::new(0.0, FLOW.h), Size::new(FLOW.w, 0.0)] {
        app.resize(collapsed, 1.0);
        app.resize(FLOW, 1.0);
        assert_eq!(
            page_of(&app),
            2,
            "a collapse to {collapsed:?} reset the page"
        );
    }
}

#[path = "tx_support/warning_edges.rs"]
mod warning_edges;

#[path = "tx_support/warning_viewport.rs"]
mod warning_viewport;
