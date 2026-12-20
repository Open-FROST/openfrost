#![forbid(unsafe_code)]

//! Each input and output of `Linear details` is a group that holds its amount and its
//! identifiers. An identifier is read-only text a screen reader moves through by character and by
//! word, and no part of it goes missing without the node saying so.

use ofw_ui::{
    A11yAction, A11yNode, A11yResult, A11ySnapshot, A11yValue, App, Role, Size, States, Theme,
    TxDiagram, TxInput, TxModel, TxOutput,
};

/// `PART_CHARS` is the most characters one identifier node holds, and `MAX_PARTS` the most nodes
/// one identifier takes.
const PART_CHARS: usize = 65_536;
const MAX_PARTS: usize = 4;
const ADDRESS: &str = "tb1p0123456789abcdef0123456789abcdef0123456789abcdef0123456789ab";

fn model(script: &str) -> TxModel {
    let input = TxInput {
        outpoint: "deadbeef:0".into(),
        value_sats: Some(200_000),
        address_or_script: "tb1pinput0".into(),
        label: Some("Vault".into()),
        sequence: 0xFFFF_FFFD,
        sighash_type: Some("ALL".into()),
    };
    let output = TxOutput {
        index: 0,
        value_sats: 150_000,
        address: Some(ADDRESS.into()),
        script_hex: script.into(),
        is_inferred_change: false,
        label: None,
    };
    TxModel {
        version: 2,
        lock_time: 0,
        rbf_signaled: true,
        weight_wu: Some(800),
        inputs: vec![input],
        outputs: vec![output],
        warnings: Vec::new(),
    }
}

fn app_for(script: &str) -> App {
    let mut app = App::new(Box::new(TxDiagram::new(model(script))), Theme::light());
    app.resize(Size::new(520.0, 400.0), 1.0);
    if let Err(err) = app.a11y_snapshot().validate() {
        panic!("the snapshot is invalid: {err:?}");
    }
    app
}

fn node<'a>(snap: &'a A11ySnapshot, name: &str) -> &'a A11yNode {
    let found = snap.nodes.iter().find(|n| n.name == name);
    found.unwrap_or_else(|| panic!("no node {name}"))
}

/// `texts` lists the name and text of each child of `parent` whose name starts with `prefix`, and
/// checks that each is read-only text with `TextInfo`.
fn texts(snap: &A11ySnapshot, parent: &A11yNode, prefix: &str) -> Vec<(String, String)> {
    let children = parent.children.iter().filter_map(|id| snap.node(*id));
    let named = children.filter(|n| n.name.starts_with(prefix));
    named
        .map(|n| {
            assert_eq!(n.role, Role::Text, "{}", n.name);
            assert!(n.states.contains(States::READ_ONLY), "{} read-only", n.name);
            let text = n.text.as_ref();
            let text = text.unwrap_or_else(|| panic!("{} has no TextInfo", n.name));
            (n.name.clone(), text.value.clone())
        })
        .collect()
}

fn one(name: &str, text: &str) -> Vec<(String, String)> {
    vec![(name.to_string(), text.to_string())]
}

/// `assert_amount` checks that `entry` is a group without a value whose `Amount` text holds `sats`.
fn assert_amount(snap: &A11ySnapshot, entry: &A11yNode, sats: i64) {
    assert_eq!(entry.role, Role::Group, "{} is a group", entry.name);
    assert_eq!(
        entry.value, None,
        "{} leaves its amount to a child",
        entry.name
    );
    let amount = entry.children.iter().filter_map(|id| snap.node(*id));
    let amount = amount.filter(|n| n.name == "Amount").collect::<Vec<_>>();
    assert_eq!(amount.len(), 1, "{} has one amount", entry.name);
    assert_eq!(amount[0].role, Role::Text);
    let exact = matches!(amount[0].value, Some(A11yValue::Int { value: Some(v), .. }) if v == sats);
    assert!(exact, "{} amount {:?}", entry.name, amount[0].value);
}

#[test]
fn an_entry_is_a_group_of_its_amount_and_its_identifiers() {
    let app = app_for("5120aa");
    let snap = app.a11y_snapshot();
    let (inp, out) = (node(&snap, "Input 1"), node(&snap, "Output 1"));
    assert_amount(&snap, inp, 200_000);
    assert_amount(&snap, out, 150_000);
    assert_eq!(texts(&snap, inp, "Outpoint"), one("Outpoint", "deadbeef:0"));
    let held = texts(&snap, inp, "Address or script");
    assert_eq!(held, one("Address or script", "tb1pinput0"));
    assert_eq!(texts(&snap, out, "Address"), one("Address", ADDRESS));
    assert_eq!(texts(&snap, out, "Script"), one("Script", "5120aa"));
    let desc = |n: &A11yNode| n.description.clone().unwrap_or_default();
    for shown in ["deadbeef:0", "tb1pinput0"] {
        assert!(!desc(inp).contains(shown), "Input 1 repeats {shown}");
    }
    assert!(desc(inp).contains("sighash ALL") && desc(inp).contains("Wallet label, Vault"));
    for shown in [ADDRESS, "5120aa"] {
        assert!(!desc(out).contains(shown), "Output 1 repeats {shown}");
    }
}

#[test]
fn a_script_that_fits_one_node_is_published_whole() {
    let script = "ab".repeat(PART_CHARS / 2);
    let app = app_for(&script);
    let snap = app.a11y_snapshot();
    let parts = texts(&snap, node(&snap, "Output 1"), "Script");
    assert_eq!(parts, one("Script", &script));
}

#[test]
fn a_longer_script_splits_at_a_byte_boundary_and_keeps_its_last_byte() {
    let head = "ab".repeat(PART_CHARS / 2);
    let app = app_for(&format!("{head}cd"));
    let snap = app.a11y_snapshot();
    let parts = texts(&snap, node(&snap, "Output 1"), "Script");
    let want = vec![
        ("Script, part 1 of 2".to_string(), head),
        ("Script, part 2 of 2".to_string(), "cd".to_string()),
    ];
    assert_eq!(parts, want);
}

#[test]
fn a_script_past_the_node_cap_says_how_many_bytes_are_not_shown() {
    let script = "ab".repeat(MAX_PARTS * PART_CHARS / 2 + 3);
    let app = app_for(&script);
    let snap = app.a11y_snapshot();
    let parts = texts(&snap, node(&snap, "Output 1"), "Script");
    assert_eq!(parts.len(), MAX_PARTS);
    for (i, (name, text)) in parts.iter().enumerate() {
        let n = i + 1;
        let want = match n {
            MAX_PARTS => format!("Script, part {n} of {MAX_PARTS}, 3 more bytes not shown"),
            _ => format!("Script, part {n} of {MAX_PARTS}"),
        };
        assert_eq!(name, &want);
        assert_eq!(text, &script[i * PART_CHARS..n * PART_CHARS], "{name}");
    }
}

#[test]
fn an_identifier_is_read_but_takes_no_caret_or_selection_move() {
    let mut app = app_for(&"ab".repeat(300));
    let snap = app.a11y_snapshot();
    let ids: Vec<_> = ["Outpoint", "Script"]
        .map(|name| node(&snap, name).id)
        .into();
    for id in ids {
        for action in [A11yAction::SetCaret(3), A11yAction::SetSelection(0, 5)] {
            let (result, _) = app.perform_a11y(id, action, None);
            assert_eq!(result, A11yResult::Unsupported);
        }
    }
}

#[test]
fn blank_parts_cannot_hide_a_script_beyond_the_node_cap() {
    let blank = " ".repeat(PART_CHARS * MAX_PARTS);
    let snap = app_for(&format!("{blank}5120aa")).a11y_snapshot();
    assert_eq!(
        texts(&snap, node(&snap, "Output 1"), "Script"),
        one("Script", "5120aa")
    );
    let snap = app_for(&blank).a11y_snapshot();
    assert!(texts(&snap, node(&snap, "Output 1"), "Script").is_empty());
}
