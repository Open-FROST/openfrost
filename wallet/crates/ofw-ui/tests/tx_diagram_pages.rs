#![forbid(unsafe_code)]

//! One page model drives the diagram's paint, its pointer pagers and its `Linear details`. Every
//! input, output and warning shows on exactly one page, and each pager names the page it paints.

use std::any::Any;
use std::collections::BTreeMap;

use ofw_ui::{
    A11yAction, A11yKey, A11yResult, App, Canvas, Event, Key, Mods, MouseButton, NodeId, NodeIdMap,
    Point, Rect, Size, Theme, TxDiagram, TxInput, TxModel, TxOutput,
};

const FLOW: Size = Size::new(760.0, 320.0);

fn input(i: usize) -> TxInput {
    TxInput {
        outpoint: format!("aa:{i}"),
        value_sats: Some(10_000),
        address_or_script: "tb1pinput".into(),
        label: None,
        sequence: 0xFFFF_FFFD,
        sighash_type: None,
    }
}

fn output(index: usize) -> TxOutput {
    TxOutput {
        index,
        value_sats: 1_000,
        address: Some(format!("tb1pout{index}")),
        script_hex: "5120aa".into(),
        is_inferred_change: false,
        label: None,
    }
}

fn model(inputs: usize, outputs: usize, warnings: &[&str]) -> TxModel {
    TxModel {
        version: 2,
        lock_time: 0,
        rbf_signaled: true,
        weight_wu: Some(800),
        inputs: (0..inputs).map(input).collect(),
        outputs: (0..outputs).map(output).collect(),
        warnings: warnings.iter().map(|w| (*w).to_string()).collect(),
    }
}

fn diagram_app(diagram: TxDiagram, theme: Theme, size: Size) -> (App, NodeId) {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("pages-tx"));
    let mut app = App::with_id_map(Box::new(diagram.with_id(id)), theme, ids);
    app.resize(size, 1.0);
    let _ = app.set_focus(Some(id));
    (app, id)
}

fn press(app: &mut App, key: Key) {
    let _ = app.handle(Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    });
}

fn click(app: &mut App, at: Point) {
    let _ = app.handle(Event::MouseDown {
        at,
        button: MouseButton::Left,
        clicks: 1,
        mods: Mods::NONE,
    });
}

fn page_of(app: &App) -> usize {
    (app.root() as &dyn Any)
        .downcast_ref::<TxDiagram>()
        .unwrap()
        .visual_page()
}

fn node_bounds(app: &App, name: &str) -> Option<Rect> {
    let snap = app.a11y_snapshot();
    snap.nodes.iter().find(|n| n.name == name).map(|n| n.bounds)
}

/// `detail_entries` names each input and output entry of `Linear details` with its bounds.
fn detail_entries(app: &App) -> Vec<(String, Rect)> {
    let snap = app.a11y_snapshot();
    let details = snap.nodes.iter().find(|n| n.name == "Linear details");
    let kids = details.map(|d| d.children.clone()).unwrap_or_default();
    kids.iter()
        .filter_map(|&k| snap.node(k))
        .filter(|n| n.name.starts_with("Input ") || n.name.starts_with("Output "))
        .map(|n| (n.name.clone(), n.bounds))
        .collect()
}

fn frame(app: &mut App) -> Vec<u32> {
    let canvas: &Canvas = app.render();
    let (w, h) = (canvas.width(), canvas.height());
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| canvas.pixel(x, y))
        .collect()
}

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

#[test]
fn an_exhausted_side_paints_no_earlier_entries_again() {
    let (mut app, _) = diagram_app(TxDiagram::new(model(33, 64, &[])), Theme::light(), FLOW);
    let first = frame(&mut app);
    let inputs = node_bounds(&app, "Inputs").unwrap();
    press(&mut app, Key::Right);
    press(&mut app, Key::Right);
    assert_eq!(page_of(&app), 2);
    let last = frame(&mut app);
    let w = app.render().width() as usize;
    let column = |px: &[u32]| -> Vec<u32> {
        let x0 = inputs.x.ceil() as usize;
        let x1 = inputs.right().floor() as usize;
        px.chunks(w).flat_map(|row| row[x0..x1].to_vec()).collect()
    };
    assert!(
        column(&first) != column(&last),
        "page 3 repaints page 1's inputs"
    );
    assert!(detail_entries(&app)
        .iter()
        .all(|(n, _)| !n.starts_with("Input ")));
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
