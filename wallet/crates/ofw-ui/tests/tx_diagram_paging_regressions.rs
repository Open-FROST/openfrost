#![forbid(unsafe_code)]

use std::any::Any;
use std::collections::BTreeSet;

use ofw_ui::{
    A11yAction, A11yKey, A11yResult, A11yValue, App, Event, Key, Mods, NodeId, NodeIdMap, Size,
    Theme, TxDiagram, TxInput, TxModel, TxOutput, MAX_BTC_SATS,
};

fn mk_in(outpoint: &str, value_sats: Option<u64>) -> TxInput {
    TxInput {
        outpoint: outpoint.into(),
        value_sats,
        address_or_script: "tb1pinput".into(),
        label: None,
        sequence: 0xFFFF_FFFD,
        sighash_type: None,
    }
}

fn mk_out(index: usize, value_sats: u64) -> TxOutput {
    TxOutput {
        index,
        value_sats,
        address: Some(format!("tb1pout{index}")),
        script_hex: "5120aa".into(),
        is_inferred_change: false,
        label: None,
    }
}

fn find_id(app: &App, name: &str) -> NodeId {
    app.a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.name == name)
        .unwrap()
        .id
}

fn colliding_warnings_model() -> TxModel {
    let mut warnings: Vec<String> = (0..124).map(|i| format!("Warn {i}")).collect();
    warnings.extend(["Fee".into(), "Fee".into(), "Fee#1".into()]);
    TxModel {
        version: 2,
        lock_time: 0,
        rbf_signaled: false,
        weight_wu: Some(400),
        inputs: vec![
            mk_in("a:0", Some(20_000)),
            mk_in("a:0", Some(20_000)),
            mk_in("a:0#1", Some(20_000)),
        ],
        outputs: vec![mk_out(0, 50_000)],
        warnings,
    }
}

fn large_inputs_model(warnings: Vec<String>) -> TxModel {
    TxModel {
        version: 2,
        lock_time: 0,
        rbf_signaled: true,
        weight_wu: Some(401),
        inputs: (0..40)
            .map(|i| mk_in(&format!("aa:{i}"), Some(10_000)))
            .collect(),
        outputs: vec![mk_out(0, 100_000)],
        warnings,
    }
}

/// `warning_values` lists the warning texts the details of the current page hold.
fn warning_values(app: &App) -> Vec<(NodeId, String)> {
    let snap = app.a11y_snapshot();
    snap.nodes
        .iter()
        .filter(|n| n.name == "Transaction warning")
        .filter_map(|n| match &n.value {
            Some(A11yValue::Text(s)) => Some((n.id, s.to_string())),
            _ => None,
        })
        .collect()
}

#[test]
fn tx_diagram_paginates_127_warnings_avoids_hash_collisions_and_has_detail_fee() {
    let mut app = App::new(
        Box::new(TxDiagram::new(colliding_warnings_model())),
        Theme::light(),
    );
    app.resize(Size::new(680.0, 320.0), 1.0);
    let snap = app.a11y_snapshot();
    let details = snap.node(find_id(&app, "Linear details")).unwrap();
    assert!(details
        .children
        .iter()
        .any(|&c| snap.node(c).unwrap().name == "Transaction fee"));
    assert_ne!(
        snap.node(find_id(&app, "Input 1")).unwrap().bounds,
        details.bounds
    );
    // 127 warnings at four a page take 32 pages. The last page holds "Fee", "Fee", "Fee#1".
    for _ in 0..31 {
        let more = find_id(&app, "Additional entries");
        let res = app.perform_a11y(more, A11yAction::Press, None).0;
        assert_eq!(res, A11yResult::Handled);
    }
    assert!(!app.is_locked());
    let last = warning_values(&app);
    let texts: Vec<&str> = last.iter().map(|(_, s)| s.as_str()).collect();
    assert_eq!(texts, ["Fee", "Fee", "Fee#1"]);
    let ids: BTreeSet<NodeId> = last.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids.len(), 3, "colliding warnings share an id");
}

fn warned_frame(warning: &str) -> Vec<u32> {
    let mut warned = large_inputs_model(vec![warning.into()]);
    warned.inputs.truncate(1);
    let mut app = App::new(Box::new(TxDiagram::new(warned)), Theme::light());
    app.resize(Size::new(760.0, 320.0), 1.0);
    app.render().pixels().to_vec()
}

#[test]
fn tx_diagram_paints_warnings_and_supports_keyboard_visual_paging() {
    let unusual = warned_frame("Unusual output script");
    assert!(
        unusual != warned_frame("Unusual change script"),
        "warning text unpainted"
    );
    let mut ids = NodeIdMap::new();
    let did = ids.id_for_key(A11yKey::widget("vis-tx"));
    let big = TxDiagram::new(large_inputs_model(Vec::new())).with_id(did);
    let mut app = App::with_id_map(Box::new(big), Theme::light(), ids);
    app.resize(Size::new(760.0, 320.0), 1.0);
    let _ = app.set_focus(Some(did));
    let first = app.render().pixels().to_vec();
    for (key, page_differs) in [(Key::Right, true), (Key::Left, false)] {
        let _ = app.handle(Event::Key {
            key,
            mods: Mods::NONE,
            down: true,
        });
        let now = app.render().pixels().to_vec();
        assert_eq!(now != first, page_differs, "{key:?}");
    }
}

#[test]
fn tx_diagram_pages_visually_via_keyboard() {
    let mut ids = NodeIdMap::new();
    let did = ids.id_for_key(A11yKey::widget("page-tx"));
    let big = large_inputs_model(Vec::new());
    let mut app = App::with_id_map(
        Box::new(TxDiagram::new(big).with_id(did)),
        Theme::light(),
        ids,
    );
    app.resize(Size::new(760.0, 320.0), 1.0);
    let _ = app.set_focus(Some(did));
    let _ = app.handle(Event::Key {
        key: Key::Right,
        mods: Mods::NONE,
        down: true,
    });
    let page = (app.root() as &dyn Any)
        .downcast_ref::<TxDiagram>()
        .unwrap()
        .visual_page();
    assert_eq!(page, 1);
}

fn max_supply_model() -> TxModel {
    TxModel {
        version: 2,
        lock_time: 0,
        rbf_signaled: true,
        weight_wu: Some(401),
        inputs: vec![mk_in("aa:0", Some(MAX_BTC_SATS))],
        outputs: vec![mk_out(0, MAX_BTC_SATS - 2_000)],
        warnings: Vec::new(),
    }
}

#[test]
fn tx_diagram_wraps_narrow_200_percent_and_keeps_focus_on_reflow() {
    let mut ids = NodeIdMap::new();
    let did = ids.id_for_key(A11yKey::widget("wrap-tx"));
    let mut app = App::with_id_map(
        Box::new(TxDiagram::new(max_supply_model()).with_id(did)),
        Theme::light().with_text_scale(2.0),
        ids,
    );
    app.resize(Size::new(260.0, 400.0), 1.0);
    let _ = app.set_focus(Some(did));
    let tx_id = find_id(&app, "Transaction");
    let h_narrow = app.a11y_snapshot().node(tx_id).unwrap().bounds.h;
    app.resize(Size::new(900.0, 600.0), 1.0);
    assert_eq!(app.focus(), Some(did));
    assert!(h_narrow > app.a11y_snapshot().node(tx_id).unwrap().bounds.h);
}

fn warning_collision() -> (App, TxModel) {
    let prefix = "[".repeat(20);
    let mut tx = large_inputs_model(vec![format!("{prefix}A"), format!("{prefix}B")]);
    tx.inputs.truncate(1);
    let diagram = TxDiagram::new(tx.clone()).force_linear(true);
    let mut app = App::new(Box::new(diagram), Theme::light());
    app.resize(Size::new(900.0, 600.0), 1.0);
    let _ = app.take_a11y_events();
    (app, tx)
}

#[test]
fn warning_reorder_preserves_source_identity_even_with_equal_speech() {
    let (mut app, mut tx) = warning_collision();
    let mut before = warning_values(&app);
    assert_eq!(before[0].1, before[1].1);
    before.reverse();
    tx.warnings.reverse();
    let _ = app.update_root(|root, _| {
        let diagram = (root as &mut dyn Any).downcast_mut::<TxDiagram>().unwrap();
        diagram.set_model(tx);
    });
    assert_eq!(warning_values(&app), before);
    let details = find_id(&app, "Linear details");
    assert!(app
        .take_a11y_events()
        .contains(&ofw_ui::A11yEvent::Reordered(details)));
}

#[test]
fn warning_details_keep_the_distinguishing_suffix_navigable() {
    let (app, _) = warning_collision();
    let snap = app.a11y_snapshot();
    snap.validate().unwrap();
    for ((id, _), suffix) in warning_values(&app).iter().zip(["A", "B"]) {
        let node = snap.node(*id).unwrap();
        let text = node.text.as_ref().expect("readable warning details");
        assert_eq!(text.value, format!("{}{suffix}", "[U+005B]".repeat(20)));
        assert!(node.states.contains(ofw_ui::States::READ_ONLY));
    }
}

#[test]
fn long_blank_warning_uses_the_fallback() {
    let tx = large_inputs_model(vec![" ".repeat(161)]);
    let app = App::new(Box::new(TxDiagram::new(tx)), Theme::light());
    assert_eq!(warning_values(&app)[0].1, "Warning");
}

#[test]
fn rebuild_keeps_warning_ids_across_duplicate_and_truncated_values() {
    let (mut app, mut tx) = warning_collision();
    tx.warnings.push(tx.warnings[0].clone());
    let rebuild = |app: &mut App, model| {
        let _ = app.update_root(|root, _| {
            let id = root.id();
            let diagram = (root as &mut dyn Any).downcast_mut::<TxDiagram>().unwrap();
            *diagram = TxDiagram::new(model).with_id(id).force_linear(true);
        });
        app.a11y_snapshot().validate().unwrap();
        warning_values(app)
    };
    let mut before = rebuild(&mut app, tx.clone());
    assert_ne!(before[0].0, before[2].0);
    before.swap(0, 1);
    tx.warnings.swap(0, 1);
    assert_eq!(rebuild(&mut app, tx), before);
}

#[test]
fn navigable_warning_exposes_only_painted_source_cells() {
    let raw = format!("  [  e\u{301}{}Z", "b".repeat(170));
    let mut tx = max_supply_model();
    tx.warnings.push(raw);
    let diagram = TxDiagram::new(tx).force_linear(true);
    let mut app = App::new(Box::new(diagram), Theme::light());
    app.resize(Size::new(320.0, 800.0), 1.0);
    let snap = app.a11y_snapshot();
    snap.validate().unwrap();
    let node = snap.node(warning_values(&app)[0].0).unwrap();
    let info = node.text.as_ref().unwrap();
    assert!(info.value.starts_with("  [U+005B]  e\u{301}"));
    let cells = &info.char_bounds;
    assert_eq!(cells.len(), info.scalar_len());
    assert!(cells[..2].iter().all(|r| r.is_empty()));
    assert!(cells[2..10].iter().all(|r| *r == cells[2]));
    assert!(cells[2].intersect(node.bounds).is_some());
    assert!(cells[11].is_empty());
    assert_eq!(cells[12], cells[13]);
    assert!(cells[165].y > cells[2].y);
    assert!(cells[166..].iter().all(|r| r.is_empty()));
}
