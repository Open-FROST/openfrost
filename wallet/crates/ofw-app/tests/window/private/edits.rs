use super::*;
use ofw_ui::{TextField, Widget};

const LABEL: &str = "Payment label";
const SPLIT: usize = 20;
const REASON: &str = "Private key refused.";

fn focused(section: &str, name: &str) -> (App, NodeId) {
    let mut app = wallet(fixtures::normal());
    open(&mut app, section);
    if name == "BIP-329 text" {
        open(&mut app, "Wallet");
        open(&mut app, "Import labels");
    }
    let id = node(&app, Role::TextField, name).id;
    act(&mut app, id, A11yAction::Focus);
    (app, id)
}

fn shortcut(app: &mut App, key: char) -> Vec<AppEffect> {
    app.handle(Event::Key {
        down: true,
        key: Key::Char(key),
        mods: Mods {
            cmd: true,
            ..Mods::NONE
        },
    })
}

fn check_refused(app: &mut App, id: NodeId, prior: &str, denied: &str, effects: &[AppEffect]) {
    let _ = app.render();
    let tree = app.a11y_snapshot();
    let node = tree.node(id).unwrap();
    let info = node.text.as_ref().unwrap();
    assert_eq!(info.marked_range, None);
    assert_eq!(info.value, prior);
    assert!(!tree.to_json().contains(denied));
    assert!(!format!("{tree:?}{effects:?}").contains(denied));
    safe(app);
    refusal(effects);
    shortcut(app, 'a');
    let copy = shortcut(app, 'c');
    assert_eq!(
        copy.iter().find_map(|e| match e {
            AppEffect::Clipboard(s) => Some(s.as_str()),
            _ => None,
        }),
        (!prior.is_empty()).then_some(prior)
    );
    assert!(node.states.contains(States::INVALID));
    assert_eq!(node.description.as_deref(), Some(REASON));
}

fn mark(app: &mut App, text: &str) {
    app.handle(Event::ImePreedit {
        text: text.into(),
        caret: text.len(),
    });
}

#[test]
fn refused_final_piece_cancels_the_previous_mark() {
    for commit in [true, false] {
        let (mut app, id) = focused("Receive", LABEL);
        let (start, end) = WIF.split_at(SPLIT);
        app.handle(Event::ImeCommit(start.into()));
        mark(&mut app, "pending");
        let mut ev = if commit {
            Event::ImeCommit(end.into())
        } else {
            Event::ImePreedit {
                text: end.into(),
                caret: end.len(),
            }
        };
        let (_, effects) = app.handle_event_mut(&mut ev);
        assert!(!format!("{ev:?}").contains(end));
        check_refused(&mut app, id, start, WIF, &effects);
    }
}

#[test]
fn assembled_edits_never_reach_copy_or_the_tree() {
    let uri = format!("bitcoin:{DEST}?label={}", WIF.replace('5', "%35"));
    let json = format!(
        r#"{{"type":"tx","label":"{}"}}"#,
        WIF.replace('5', "\\u0035")
    );
    for (section, name, denied) in [
        ("Receive", LABEL, WIF),
        ("Send", "Address 1", &uri),
        ("Settings", "BIP-329 text", &json),
    ] {
        let (mut app, id) = focused(section, name);
        let (start, end) = denied.split_at(denied.len() - SPLIT);
        app.handle(Event::Text(start.into()));
        let effects = app.handle(Event::Text(end.into()));
        check_refused(&mut app, id, start, denied, &effects);
        let effects = app.handle(Event::Paste(denied.into()));
        check_refused(&mut app, id, start, denied, &effects);
        let (result, effects) = app.perform_a11y(
            id,
            A11yAction::SetText,
            Some(A11yValue::Text(denied.into())),
        );
        assert_eq!(result, A11yResult::Rejected);
        check_refused(&mut app, id, start, denied, &effects);
    }
}

fn field(w: &mut dyn Widget, id: NodeId) -> Option<&mut TextField> {
    if w.id() == id {
        return (w as &mut dyn std::any::Any).downcast_mut();
    }
    w.children_mut()
        .into_iter()
        .find_map(|child| field(child, id))
}

#[test]
fn programmatic_assignment_preserves_the_last_accepted_value() {
    let (mut app, id) = focused("Receive", LABEL);
    app.handle(Event::Text("prior".into()));
    mark(&mut app, "pending");
    let effects = app.update_root(|root, _| field(root, id).unwrap().set_value(XPRV));
    check_refused(&mut app, id, "prior", XPRV, &effects);
    app.handle(Event::Text("new".into()));
    let label = node(&app, Role::TextField, LABEL);
    assert!(!label.states.contains(States::INVALID));
    assert_eq!(label.text.unwrap().value, "new");
}

#[test]
fn oversize_input_has_a_distinct_error() {
    const OVERSIZE: usize = 100_000;
    let long = "a".repeat(OVERSIZE);
    let (mut app, _) = focused("Receive", LABEL);
    let effects = app.handle(Event::Paste(long.clone()));
    assert!(effects
        .iter()
        .any(|e| matches!(e, AppEffect::Announce(a) if a.text == "Text too long.")));
    assert_eq!(
        node(&app, Role::TextField, LABEL).description.as_deref(),
        Some("Text too long.")
    );
    let mut book = fixtures::normal().issuance;
    assert!(matches!(book.open(&long), Err(ofw_app::IssueError::Label)));
    let mut draft = ofw_app::send::Draft::default();
    draft.payees[0] = ofw_app::send::Payee::new(&long, "100");
    assert!(matches!(
        draft.review(&mut book, &[], &[]),
        Err(ofw_app::send::Problem::Address(0))
    ));
}

#[cfg(target_os = "macos")]
mod native {
    use super::*;
    use ofw_mac::text_input::{
        drive_begin_key_down, drive_insert_text, drive_set_marked_text, drive_unmark_text,
        ImeState, Utf16Range,
    };
    const NONE: Utf16Range = Utf16Range::NOT_FOUND;

    fn marked(app: &mut App, ime: &mut ImeState, text: &str, range: Utf16Range) {
        drive_set_marked_text(app, ime, text.into(), Utf16Range::new(text.len(), 0), range);
    }

    #[test]
    fn marked_replacement_checks_the_whole_edit_before_removing_any_text() {
        for commit in [false, true] {
            let (mut app, id) = focused("Receive", LABEL);
            let mut ime = ImeState::new();
            let (start, end) = WIF.split_at(SPLIT);
            app.handle(Event::Text("prior".into()));
            marked(&mut app, &mut ime, start, NONE);
            assert_eq!(ime.marked_text(), Some(start));
            let range = Utf16Range::new("prior".len() + SPLIT, 0);
            if commit {
                drive_insert_text(&mut app, &mut ime, end.into(), range);
            } else {
                marked(&mut app, &mut ime, end, range);
            }
            assert!(ime.marked_text().is_none());
            drive_unmark_text(&mut app, &mut ime);
            let tree = app.a11y_snapshot();
            let label = tree.node(id).unwrap();
            let info = label.text.as_ref().unwrap();
            assert_eq!(info.value, "prior");
            assert!(info.marked_range.is_none());
            assert_eq!(label.description.as_deref(), Some(REASON));
            assert!(!format!("{ime:?}{tree:?}").contains(WIF));
            shortcut(&mut app, 'a');
            assert!(shortcut(&mut app, 'c').contains(&AppEffect::Clipboard("prior".into())));
            safe(&app);
        }
    }

    #[test]
    fn pending_insertions_are_checked_as_a_unit() {
        let (mut app, _) = focused("Receive", LABEL);
        let mut ime = ImeState::new();
        assert!(drive_begin_key_down(&mut app, &mut ime));
        let (start, end) = WIF.split_at(SPLIT);
        for piece in [start, end] {
            drive_insert_text(&mut app, &mut ime, piece.into(), NONE);
        }
        assert!(ime.finish_key_down(None).is_empty());
        assert_eq!(
            node(&app, Role::TextField, LABEL).description.as_deref(),
            Some(REASON)
        );
        safe(&app);
    }
}

#[test]
fn rejecting_a_commit_cancels_a_queued_command_and_keeps_the_error() {
    let (mut app, id) = focused("Send", "Address 1");
    let (start, end) = WIF.split_at(SPLIT);
    app.handle(Event::Text(start.into()));
    mark(&mut app, "x");
    open(&mut app, "Add recipient");
    let effects = app.handle(Event::ImeCommit(end.into()));
    assert!(!app
        .a11y_snapshot()
        .nodes
        .iter()
        .any(|n| n.name == "Address 2"));
    check_refused(&mut app, id, start, WIF, &effects);
}

#[cfg(target_os = "macos")]
#[test]
fn a_refused_native_commit_keeps_the_field_live_while_waiting() {
    use ofw_mac::text_input::{drive_insert_text, drive_set_marked_text, ImeState, Utf16Range};
    let (mut app, id) = focused("Send", "Address 1");
    let mut ime = ImeState::new();
    let (start, end) = WIF.split_at(SPLIT);
    app.handle(Event::Text(start.into()));
    drive_set_marked_text(
        &mut app,
        &mut ime,
        "x".into(),
        Utf16Range::new(1, 0),
        Utf16Range::NOT_FOUND,
    );
    open(&mut app, "Add recipient");
    drive_insert_text(&mut app, &mut ime, end.into(), Utf16Range::NOT_FOUND);
    let addr = node(&app, Role::TextField, "Address 1");
    assert_eq!(addr.id, id);
    assert_eq!(addr.description.as_deref(), Some(REASON));
    assert_eq!(addr.text.unwrap().value, start);
    assert!(!ime.has_marked_text());
    safe(&app);
}

#[test]
fn escaped_label_text_is_refused_before_import() {
    let (mut app, id) = focused("Settings", "BIP-329 text");
    let prefix = &XPRV[..XPRV.len() - 1];
    for label in [
        format!(r"\\u00a{}", WIF.replace('J', r"\u004a")),
        format!(r"\n{prefix}"),
        format!(r"\ud83d\ude03{prefix}"),
        WIF.replacen('5', "%35", 1).replace('J', r"\u004a"),
    ] {
        let input = format!(r#"{{"type":"tx","label":"{label}"}}"#);
        let effects = app.handle(Event::Paste(input.clone()));
        check_refused(&mut app, id, "", &input, &effects);
    }
}
