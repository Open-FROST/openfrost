//! This module maps platform-free `ofw-ui` accessibility data onto macOS `NSAccessibility` values.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use ofw_ui::{
    A11yEvent, A11yNode, A11ySnapshot, NodeId, Point, Politeness, Priority, Rect, Role, States,
};

/// `NSAccessibilityPriorityMedium` tells VoiceOver to speak after the current utterance finishes.
pub const PRIORITY_MEDIUM: i64 = 50;
/// `NSAccessibilityPriorityHigh` tells VoiceOver to interrupt ongoing speech immediately.
pub const PRIORITY_HIGH: i64 = 90;

const ROLE_TABLE: [(Role, &str, Option<&str>); Role::ALL.len()] = [
    (Role::Window, "AXWindow", Some("AXStandardWindow")),
    (Role::Navigation, "AXGroup", Some("AXLandmarkNavigation")),
    (Role::Main, "AXGroup", Some("AXLandmarkMain")),
    (Role::Header, "AXGroup", Some("AXLandmarkBanner")),
    (Role::StatusBar, "AXGroup", Some("AXApplicationStatus")),
    (Role::Group, "AXGroup", None),
    (Role::Dialog, "AXWindow", Some("AXDialog")),
    (Role::AlertDialog, "AXWindow", Some("AXSystemDialog")),
    (Role::Heading, "AXHeading", None),
    (Role::Text, "AXStaticText", None),
    (Role::Link, "AXLink", None),
    (Role::Image, "AXImage", None),
    (Role::Separator, "AXSplitter", None),
    (Role::Button, "AXButton", None),
    (Role::CheckBox, "AXCheckBox", None),
    (Role::RadioButton, "AXRadioButton", None),
    (Role::ComboBox, "AXComboBox", None),
    (Role::TextField, "AXTextField", None),
    (
        Role::SecureTextField,
        "AXTextField",
        Some("AXSecureTextField"),
    ),
    (Role::SearchField, "AXTextField", Some("AXSearchField")),
    (Role::Slider, "AXSlider", None),
    (Role::SpinButton, "AXIncrementor", None),
    (Role::ProgressBar, "AXProgressIndicator", None),
    (Role::Menu, "AXMenu", None),
    (Role::MenuItem, "AXMenuItem", None),
    (Role::CheckMenuItem, "AXMenuItem", Some("AXToggle")),
    (Role::RadioMenuItem, "AXMenuItem", None),
    (Role::List, "AXList", None),
    (Role::ListItem, "AXRow", None),
    (Role::Table, "AXTable", None),
    (Role::Row, "AXRow", Some("AXTableRow")),
    (Role::ColumnHeader, "AXButton", Some("AXSortButton")),
    (Role::RowHeader, "AXCell", None),
    (Role::Cell, "AXCell", None),
];

const _: () = {
    let mut index = 0;
    while index < Role::ALL.len() {
        assert!(ROLE_TABLE[index].0 as usize == index);
        index += 1;
    }
};

/// `ns_role` returns the macOS `AXRole` and optional `AXSubrole` strings for `role`.
pub fn ns_role(role: Role) -> (&'static str, Option<&'static str>) {
    let (_, ax_role, ax_subrole) = ROLE_TABLE[role as usize];
    (ax_role, ax_subrole)
}

/// `screen_frame` flips top-left logical `bounds` into bottom-left macOS screen points.
///
/// The function returns a zero rectangle when any coordinate is non-finite or any size is negative.
pub fn screen_frame(
    bounds: Rect,
    view_height: f64,
    window_origin: (f64, f64),
) -> (f64, f64, f64, f64) {
    let (x, y, w, h) = (
        f64::from(bounds.x),
        f64::from(bounds.y),
        f64::from(bounds.w),
        f64::from(bounds.h),
    );
    let inputs_ok = x.is_finite()
        && y.is_finite()
        && w.is_finite()
        && h.is_finite()
        && view_height.is_finite()
        && window_origin.0.is_finite()
        && window_origin.1.is_finite();
    if !inputs_ok || w < 0.0 || h < 0.0 || view_height < 0.0 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let sx = window_origin.0 + x;
    let sy = window_origin.1 + (view_height - y - h);
    if !sx.is_finite() || !sy.is_finite() || !(sx + w).is_finite() || !(sy + h).is_finite() {
        return (0.0, 0.0, 0.0, 0.0);
    }
    (sx, sy, w, h)
}

/// `priority` maps a live-region [`Politeness`] setting onto a macOS announcement priority level.
pub fn priority(politeness: Politeness) -> Option<i64> {
    match politeness {
        Politeness::Off => None,
        Politeness::Polite => Some(PRIORITY_MEDIUM),
        Politeness::Assertive => Some(PRIORITY_HIGH),
    }
}

/// `announcement_priority` maps an [`ofw_ui::Announcement`] priority onto a macOS priority level.
pub fn announcement_priority(level: Priority) -> i64 {
    match level {
        Priority::Polite => PRIORITY_MEDIUM,
        Priority::Assertive => PRIORITY_HIGH,
    }
}

/// `notifications` translates one toolkit [`A11yEvent`] into macOS `AX` notification names.
///
/// [`A11yEvent::Announcement`] maps to an empty list because announcements fire once through
/// [`ofw_ui::AppEffect::Announce`].
pub fn notifications(ev: &A11yEvent) -> Vec<(&'static str, NodeId)> {
    match ev {
        A11yEvent::FocusChanged(id) => vec![("AXFocusedUIElementChanged", *id)],
        A11yEvent::ActiveDescendantChanged { container, active } => {
            vec![("AXFocusedUIElementChanged", active.unwrap_or(*container))]
        }
        A11yEvent::NameChanged(id) => vec![("AXTitleChanged", *id)],
        A11yEvent::ValueChanged(id)
        | A11yEvent::StateChanged(id)
        | A11yEvent::TextChanged { id, .. } => vec![("AXValueChanged", *id)],
        A11yEvent::CaretChanged { id, .. } | A11yEvent::SelectionTextChanged { id, .. } => {
            vec![("AXSelectedTextChanged", *id)]
        }
        A11yEvent::CompositionUpdated { id, .. } | A11yEvent::CompositionCommitted { id, .. } => {
            vec![("AXValueChanged", *id), ("AXSelectedTextChanged", *id)]
        }
        A11yEvent::SelectionChanged(id) => vec![("AXSelectedChildrenChanged", *id)],
        A11yEvent::Created(id) => vec![("AXCreated", *id)],
        A11yEvent::Destroyed(id) => vec![("AXUIElementDestroyed", *id)],
        A11yEvent::Reordered(id) => vec![("AXLayoutChanged", *id)],
        A11yEvent::RowExpanded(id) => vec![("AXRowExpanded", *id)],
        A11yEvent::RowCollapsed(id) => vec![("AXRowCollapsed", *id)],
        A11yEvent::Announcement(_) => Vec::new(),
    }
}

#[derive(Clone, Copy)]
struct HitCandidate {
    id: NodeId,
    depth: usize,
    area: f64,
}

/// `hit` finds the deepest smallest-area accessible non-root node containing `at`.
///
/// Locked snapshots, non-finite points, background hits, clipped regions and `INACCESSIBLE` modal
/// background nodes all yield `None`.
pub fn hit(snapshot: &A11ySnapshot, at: Point) -> Option<NodeId> {
    if snapshot.locked || !at.is_finite() {
        return None;
    }
    let index: BTreeMap<NodeId, &A11yNode> = snapshot.nodes.iter().map(|n| (n.id, n)).collect();
    let root = index.get(&snapshot.root)?;
    let mut visited = BTreeSet::new();
    visited.insert(snapshot.root);
    let mut best = None;
    for &child in &root.children {
        visit_hit(&index, child, 1, at, &mut visited, &mut best);
    }
    best.map(|cand| cand.id)
}

fn visit_hit(
    index: &BTreeMap<NodeId, &A11yNode>,
    id: NodeId,
    depth: usize,
    at: Point,
    visited: &mut BTreeSet<NodeId>,
    best: &mut Option<HitCandidate>,
) {
    if !visited.insert(id) {
        return;
    }
    let Some(node) = index.get(&id) else {
        return;
    };
    if is_hit_match(node, at) {
        let area = f64::from(node.bounds.w) * f64::from(node.bounds.h);
        let cand = HitCandidate { id, depth, area };
        if is_better_hit(cand, *best) {
            *best = Some(cand);
        }
    }
    for &child in &node.children {
        visit_hit(index, child, depth.saturating_add(1), at, visited, best);
    }
}

fn is_hit_match(node: &A11yNode, at: Point) -> bool {
    if node.states.contains(States::INACCESSIBLE) {
        return false;
    }
    if node.clip.is_some_and(|clip| !clip.contains(at)) {
        return false;
    }
    node.bounds.contains(at)
}

fn is_better_hit(cand: HitCandidate, best: Option<HitCandidate>) -> bool {
    let Some(prev) = best else {
        return true;
    };
    if cand.depth != prev.depth {
        cand.depth > prev.depth
    } else {
        cand.area <= prev.area
    }
}
