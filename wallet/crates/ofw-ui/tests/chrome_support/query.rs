//! Accessibility node lookup helpers shared by `tests/dialog.rs` and `tests/menu.rs`.

use ofw_ui::{App, NodeId, Role};

pub fn node_by_role(app: &App, role: Role) -> NodeId {
    app.a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.role == role)
        .unwrap()
        .id
}

pub fn node_by_name(app: &App, name: &str) -> NodeId {
    app.a11y_snapshot()
        .nodes
        .iter()
        .find(|n| n.name == name)
        .unwrap()
        .id
}
