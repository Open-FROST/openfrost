use super::composition::set_field;
use super::*;

const LABEL: &str = "Transaction label";
const NEEDS_LABEL: &str = "Enter a label (1 to 80 characters).";
const DIAGRAM: &str = "Transaction diagram";

fn focus_on(app: &mut App, role: Role, name: &str) -> NodeId {
    let id = node(app, role, name).id;
    act(app, id, A11yAction::Focus);
    assert_eq!(app.focus(), Some(id));
    id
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
