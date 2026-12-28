use super::composition::set_field;
use super::drafts::visible_error;
use super::*;
use ofw_app::replace_snapshot;

const LABEL: &str = "Transaction label";
const NEEDS_LABEL: &str = "Enter a label (1 to 80 characters).";
const THRESHOLD: &str = "Check the wallet signer threshold.";
const DIAGRAM: &str = "Transaction diagram";

fn focus_on(app: &mut App, role: Role, name: &str) -> NodeId {
    let id = node(app, role, name).id;
    act(app, id, A11yAction::Focus);
    assert_eq!(app.focus(), Some(id));
    id
}
fn focused(app: &App, role: Role, name: &str) {
    let snap = app.a11y_snapshot();
    let found = app.focus().and_then(|id| snap.node(id)).map(|n| &n.name);
    let want = node(app, role, name).id;
    assert_eq!(app.focus(), Some(want), "focus is on {found:?}");
}
fn without_funds(app: &mut App) {
    let mut w = fixtures::normal();
    w.coins.clear();
    let _ = replace_snapshot(app, w);
    check(app);
    assert!(text(app, "Payment changed. Review it again."));
}

// Thirty-four small inputs give the diagram a second page.
fn paged() -> App {
    let mut w = fixtures::normal();
    let coin = w.coins[1].clone();
    w.coins = (0..60)
        .map(|i| ofw_app::Coin {
            outpoint: format!("{:064x}:0", 100 + i),
            amount: 1_000,
            ..coin.clone()
        })
        .collect();
    let mut app = wallet(w);
    app.set_theme(Theme::light().with_text_scale(2.));
    app.resize(MIN_SIZE, 1.);
    for name in ["Send", "Fill example", "Review", "Choose signers"] {
        open(&mut app, name);
    }
    assert!(text(&app, NEEDS_LABEL));
    app
}
// What the diagram shows, apart from where the page puts it.
fn diagram_view(app: &App) -> Vec<(String, f32)> {
    let snap = app.a11y_snapshot();
    let top = node(app, Role::Group, DIAGRAM);
    let mut ids = top.children.clone();
    let mut view = Vec::new();
    while let Some(id) = ids.pop() {
        let n = snap.node(id).unwrap();
        ids.extend(&n.children);
        view.push((n.name.to_string(), n.bounds.y - top.bounds.y));
    }
    view
}

#[test]
fn a_warning_change_keeps_focus_on_the_review_heading_and_diagram() {
    for (role, name) in [(Role::Heading, "Review payment"), (Role::Group, DIAGRAM)] {
        let mut app = example();
        open(&mut app, "Choose signers");
        assert!(text(&app, NEEDS_LABEL));
        let id = focus_on(&mut app, role, name);
        set_field(&mut app, LABEL, "Lunch");
        assert!(!text(&app, NEEDS_LABEL));
        assert_eq!(node(&app, role, name).id, id);
        assert_eq!(app.focus(), Some(id));
    }
}

#[test]
fn a_warning_change_keeps_the_page_and_scroll_of_the_diagram() {
    let mut app = paged();
    focus_on(&mut app, Role::Group, DIAGRAM);
    let first = diagram_view(&app);
    press(&mut app, Key::Right);
    let second = diagram_view(&app);
    assert!(first != second);
    let top = node(&app, Role::Group, DIAGRAM).bounds;
    press(&mut app, Key::PageDown);
    let scrolled = node(&app, Role::Group, DIAGRAM).bounds;
    assert!(scrolled.y < top.y);
    set_field(&mut app, LABEL, "Lunch");
    assert!(!text(&app, NEEDS_LABEL));
    assert!(diagram_view(&app) == second, "the diagram lost its page");
    assert_eq!(node(&app, Role::Group, DIAGRAM).bounds, scrolled);
}

#[test]
fn a_new_review_gets_a_new_heading_and_diagram() {
    let mut app = example();
    let ids = |app: &App| {
        let heading = node(app, Role::Heading, "Review payment").id;
        [heading, node(app, Role::Group, DIAGRAM).id]
    };
    let before = ids(&app);
    open(&mut app, "Edit payment");
    app.release_destroyed_a11y(&before);
    open(&mut app, "Review");
    for (old, new) in before.iter().zip(ids(&app)) {
        assert_ne!(*old, new);
    }
}

#[test]
fn an_expired_review_leaves_focus_on_cancel_draft() {
    let mut app = example();
    let id = focus_on(&mut app, Role::Button, "Cancel draft");
    without_funds(&mut app);
    assert_eq!(node(&app, Role::Button, "Cancel draft").id, id);
    assert_eq!(app.focus(), Some(id));
}

#[test]
fn an_expired_signature_leaves_focus_on_cancel_draft() {
    let mut app = prepared();
    open(&mut app, "Sign as 1");
    let id = focus_on(&mut app, Role::Button, "Cancel draft");
    without_funds(&mut app);
    assert_eq!(app.focus(), Some(id));
}

#[test]
fn an_expired_review_moves_lost_focus_to_the_heading_and_never_to_a_command() {
    for lost in ["Choose signers", "Payment details", "Save draft"] {
        let mut app = example();
        focus_on(&mut app, Role::Button, lost);
        without_funds(&mut app);
        focused(&app, Role::Heading, "Send");
        press(&mut app, Key::Enter);
        press(&mut app, Key::Space);
        assert!(text(&app, "Payment changed. Review it again."));
    }
}

#[test]
fn an_expired_review_behind_a_reader_moves_focus_to_the_heading() {
    let mut app = example();
    open(&mut app, "Payment details");
    open(&mut app, "Input 1 ID");
    without_funds(&mut app);
    focused(&app, Role::Heading, "Send");
}

#[test]
fn a_refresh_leaves_an_unfocused_window_unfocused() {
    let mut app = example();
    let _ = app.set_focus(None);
    without_funds(&mut app);
    assert_eq!(app.focus(), None);
}

#[test]
fn a_command_that_leaves_the_form_without_a_press_gives_focus_to_the_heading() {
    let mut app = start(1.);
    let w = fixtures::normal();
    let own = w.issuance.open_requests().next().unwrap().address;
    fill(&mut app, "Address 1", own);
    fill(&mut app, "Amount 1 in sats", "5000");
    open(&mut app, "Review");
    focus_on(&mut app, Role::Button, "Use a new address");
    set_field(&mut app, "Address 1", DEST);
    assert!(!present(&app, "Use a new address"));
    focused(&app, Role::Heading, "Send");
}

#[test]
fn a_refused_threshold_brings_its_warning_into_view() {
    for scale in [1., 2.] {
        let mut w = fixtures::normal();
        w.threshold = (4, 3);
        let mut app = wallet(w);
        app.set_theme(Theme::light().with_text_scale(scale));
        app.resize(MIN_SIZE, 1.);
        for name in ["Send", "Fill example", "Review"] {
            open(&mut app, name);
        }
        fill(&mut app, LABEL, "Lunch");
        reach(&mut app, "Choose signers");
        press(&mut app, Key::Space);
        visible_error(&app, THRESHOLD);
        focused(&app, Role::Heading, "Review payment");
    }
}

#[test]
fn picking_coins_during_a_shortfall_keeps_focus_on_the_coin() {
    let mut app = start(1.);
    open(&mut app, "Fill example");
    set_field(&mut app, "Amount 1 in sats", "40000000");
    open(&mut app, "Review");
    open(&mut app, "Coin control");
    let id = focus_on(&mut app, Role::Button, "Pick 4");
    press(&mut app, Key::Space);
    assert!(text(&app, "Not enough funds including the fee."));
    focused(&app, Role::Button, "Remove 4");
    assert_eq!(app.focus(), Some(id));
}
