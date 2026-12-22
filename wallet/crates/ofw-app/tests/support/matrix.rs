use ofw_ui::{A11yNode, A11ySnapshot, A11yValue, App, Point, Rect, Role, Size};

const NOTE: &str = "Use this address for one payment.";
const COPY: &str = "Copy full receiving address";
const ROUNDING: f32 = 0.01;

fn contains(area: Rect, b: Rect) -> bool {
    !b.is_empty()
        && b.x >= area.x - ROUNDING
        && b.y >= area.y - ROUNDING
        && b.right() <= area.right() + ROUNDING
        && b.bottom() <= area.bottom() + ROUNDING
}
pub fn check(app: &App, name: &str, size: Size) {
    assert!(!app.is_locked());
    let snap = app.a11y_snapshot();
    snap.validate().unwrap();
    let visible = |node: &A11yNode| {
        let b = node.bounds;
        assert!(
            contains(Rect::from_origin_size(Point::ZERO, size), b)
                && node.clip.is_none_or(|clip| contains(clip, b)),
            "{name} {:?} {} {b:?} {:?}",
            node.role,
            node.name,
            node.clip
        );
    };
    let focus = snap.node(snap.focus.unwrap()).unwrap();
    visible(focus);
    required(&snap, name, visible, focus);
}
fn required(snap: &A11ySnapshot, name: &str, visible: impl Fn(&A11yNode), focus: &A11yNode) {
    match name {
        "normal-phone" => {
            assert_eq!(focus.description.as_deref(), Some("Signer 3"));
            visible(snap.node(focus.parent.unwrap()).unwrap());
            visible(label(snap, "Backup not confirmed"));
        }
        "normal-device" | "normal-checks" | "normal-phone-check" | "empty-pair" => {
            signer_dialog(snap, &visible)
        }
        _ => {}
    }
    payment(snap, name, visible, focus);
}
fn payment(snap: &A11ySnapshot, name: &str, visible: impl Fn(&A11yNode), focus: &A11yNode) {
    if name.ends_with("-request") {
        request(snap, &visible);
    }
    if name.ends_with("-paid") {
        visible(label(snap, "Payment detected"));
        assert!(!snap
            .nodes
            .iter()
            .any(|n| n.role == Role::Image || n.name == COPY));
    }
    dialogs(snap, name, visible, focus);
}
fn dialogs(snap: &A11ySnapshot, name: &str, visible: impl Fn(&A11yNode), focus: &A11yNode) {
    if name == "settings-refusals" {
        for value in [
            "Would apply 1 label",
            "2 refusals",
            "Line 2: invalid record",
            "Line 3: unknown type",
        ] {
            visible(label(snap, value));
        }
    }
    if name.ends_with("copy-warning") || name.starts_with("settings-") && name.ends_with("-warning")
    {
        let warning = snap
            .nodes
            .iter()
            .find(|n| n.role == Role::AlertDialog)
            .unwrap();
        visible(snap.node(warning.relations.described_by[0]).unwrap());
        assert_eq!(focus.name, "Cancel");
        if name.starts_with("settings-") {
            visible(snap.nodes.iter().find(|n| n.name == "Show text").unwrap());
        }
    }
}
fn label<'a>(snap: &'a A11ySnapshot, text: &str) -> &'a A11yNode {
    snap.nodes
        .iter()
        .find(|n| matches!(&n.value,Some(A11yValue::Text(s)) if s==text))
        .unwrap()
}
fn request(snap: &A11ySnapshot, visible: &impl Fn(&A11yNode)) {
    let copy = snap.nodes.iter().find(|n| n.name == COPY).unwrap();
    assert_eq!(snap.focus, Some(copy.id));
    assert_eq!(copy.description.as_deref(), Some(NOTE));
    visible(copy);
    visible(label(snap, NOTE));
    visible(snap.nodes.iter().find(|n| n.role == Role::Image).unwrap());
}

fn signer_dialog(snap: &A11ySnapshot, visible: &impl Fn(&A11yNode)) {
    let sheet = snap.nodes.iter().find(|n| n.role == Role::Dialog).unwrap();
    for child in &sheet.children {
        visible(snap.node(*child).unwrap());
    }
}
