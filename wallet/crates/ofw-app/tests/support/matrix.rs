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
    if name.ends_with("copy-warning") {
        let warning = snap
            .nodes
            .iter()
            .find(|n| n.role == Role::AlertDialog)
            .unwrap();
        visible(snap.node(warning.relations.described_by[0]).unwrap());
        assert_eq!(focus.name, "Cancel");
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
