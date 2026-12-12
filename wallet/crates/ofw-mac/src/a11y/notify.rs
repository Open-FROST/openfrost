//! This module posts macOS `NSAccessibility` notifications and live speech announcements.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Once;

use ofw_ui::{A11yEvent, A11yNode, A11ySnapshot, Announcement, NodeId, Role, States};

use crate::a11y::map;
use crate::a11y::objc_ext::{
    ns_dict, ns_number_i64, ns_string_autoreleased, retain_owned, NSAccessibilityPostNotification,
    NSAccessibilityPostNotificationWithUserInfo, NSAccessibilitySetMayContainProtectedContent,
};
use crate::objc::{class, ns_string, sel, send_id_0, AutoreleasePool, Id, OwnedObj, YES};

const AX_ANNOUNCEMENT_REQUESTED: &str = "AXAnnouncementRequested";
const AX_ANNOUNCEMENT_KEY: &str = "AXAnnouncementKey";
const AX_PRIORITY_KEY: &str = "AXPriorityKey";
const AX_ROW_COUNT_CHANGED: &str = "AXRowCountChanged";
const AX_SELECTED_ROWS_CHANGED: &str = "AXSelectedRowsChanged";
const AX_LAYOUT_CHANGED: &str = "AXLayoutChanged";

static PROTECTED_CONTENT: Once = Once::new();

/// `enable_protected_content` informs AppKit that elements may carry protected content flags.
pub(crate) fn enable_protected_content() {
    PROTECTED_CONTENT.call_once(|| {
        // SAFETY: `NSAccessibilitySetMayContainProtectedContent` takes one `BOOL` flag.
        unsafe {
            let _ = NSAccessibilitySetMayContainProtectedContent(YES);
        }
    });
}

/// `post_notification` posts `name` on `target` inside a local autorelease pool.
///
/// # Safety
///
/// `target` must be null or a live Objective-C accessibility object.
pub(crate) unsafe fn post_notification(target: Id, name: &str) {
    if target.is_null() {
        return;
    }
    let _pool = AutoreleasePool::new();
    let ns_name = ns_string(name);
    // SAFETY: `target` is live by caller contract and `ns_name` is a live `NSString`.
    unsafe { NSAccessibilityPostNotification(target, ns_name.as_ptr()) };
}

/// `post_announcement` requests VoiceOver speech on `NSApplication.sharedApplication`.
pub(crate) fn post_announcement(announcement: &Announcement) {
    if announcement.text.is_empty() {
        return;
    }
    let _pool = AutoreleasePool::new();
    // SAFETY: `NSApplication.sharedApplication` returns the live shared `NSApplication`.
    let ns_app = unsafe { send_id_0(class(c"NSApplication"), sel(c"sharedApplication")) };
    if ns_app.is_null() {
        return;
    }
    let key_text = ns_string_autoreleased(AX_ANNOUNCEMENT_KEY);
    let key_prio = ns_string_autoreleased(AX_PRIORITY_KEY);
    let val_text = ns_string_autoreleased(&announcement.text);
    let val_prio = ns_number_i64(map::announcement_priority(announcement.priority));
    let notif = ns_string(AX_ANNOUNCEMENT_REQUESTED);
    // SAFETY: Every key and value is a live autoreleased Foundation object, and `ns_app` is live.
    unsafe {
        let info = ns_dict(&[(key_text, val_text), (key_prio, val_prio)]);
        NSAccessibilityPostNotificationWithUserInfo(ns_app, notif.as_ptr(), info);
    }
}

/// `collect_event_posts` maps live `events` into retained `(target, notification)` pairs.
pub(crate) fn collect_event_posts(
    events: &[A11yEvent],
    snapshot: &A11ySnapshot,
    elements: &BTreeMap<NodeId, OwnedObj>,
    view: Id,
    coalesce_state: bool,
    posts: &mut Vec<(OwnedObj, &'static str)>,
) {
    let mut selected_rows_sent = BTreeSet::new();
    for ev in events {
        if matches!(ev, A11yEvent::Destroyed(_) | A11yEvent::Announcement(_)) {
            continue;
        }
        if coalesce_state && matches!(ev, A11yEvent::StateChanged(_)) {
            continue;
        }
        route_one_event(ev, snapshot, elements, view, &mut selected_rows_sent, posts);
    }
}

fn route_one_event(
    ev: &A11yEvent,
    snapshot: &A11ySnapshot,
    elements: &BTreeMap<NodeId, OwnedObj>,
    view: Id,
    selected_rows_sent: &mut BTreeSet<NodeId>,
    posts: &mut Vec<(OwnedObj, &'static str)>,
) {
    match ev {
        A11yEvent::Reordered(id) => push_reordered(*id, snapshot, elements, view, posts),
        A11yEvent::SelectionChanged(id) => {
            push_selection(*id, snapshot, elements, view, selected_rows_sent, posts)
        }
        _ => {
            for (name, target_id) in map::notifications(ev) {
                if let Some(node) = live_visible_node(snapshot, target_id) {
                    if node.role == Role::SecureTextField && is_secure_suppressed(ev, name) {
                        continue;
                    }
                    push_target(node.id, snapshot.root, elements, view, name, posts);
                }
            }
        }
    }
}

fn is_secure_suppressed(ev: &A11yEvent, name: &str) -> bool {
    matches!(name, "AXValueChanged" | "AXSelectedTextChanged")
        || matches!(
            ev,
            A11yEvent::StateChanged(_)
                | A11yEvent::ValueChanged(_)
                | A11yEvent::TextChanged { .. }
                | A11yEvent::CaretChanged { .. }
                | A11yEvent::SelectionTextChanged { .. }
                | A11yEvent::CompositionUpdated { .. }
                | A11yEvent::CompositionCommitted { .. }
        )
}

fn push_reordered(
    id: NodeId,
    snapshot: &A11ySnapshot,
    elements: &BTreeMap<NodeId, OwnedObj>,
    view: Id,
    posts: &mut Vec<(OwnedObj, &'static str)>,
) {
    let Some(node) = live_visible_node(snapshot, id) else {
        return;
    };
    if node.role == Role::Table {
        push_target(
            node.id,
            snapshot.root,
            elements,
            view,
            AX_ROW_COUNT_CHANGED,
            posts,
        );
    }
    push_target(
        node.id,
        snapshot.root,
        elements,
        view,
        AX_LAYOUT_CHANGED,
        posts,
    );
}

fn push_selection(
    id: NodeId,
    snapshot: &A11ySnapshot,
    elements: &BTreeMap<NodeId, OwnedObj>,
    view: Id,
    selected_rows_sent: &mut BTreeSet<NodeId>,
    posts: &mut Vec<(OwnedObj, &'static str)>,
) {
    let Some(node) = live_visible_node(snapshot, id) else {
        return;
    };
    let (target, name) = if matches!(node.role, Role::Table | Role::Row) {
        let tgt = table_selection_target(snapshot, node);
        if !selected_rows_sent.insert(tgt) {
            return;
        }
        (tgt, AX_SELECTED_ROWS_CHANGED)
    } else {
        (node.id, "AXSelectedChildrenChanged")
    };
    push_target(target, snapshot.root, elements, view, name, posts);
}

fn table_selection_target(snapshot: &A11ySnapshot, node: &A11yNode) -> NodeId {
    if node.role == Role::Row {
        if let Some(parent_id) = node.parent {
            if snapshot
                .node(parent_id)
                .is_some_and(|p| p.role == Role::Table)
            {
                return parent_id;
            }
        }
    }
    node.id
}

fn live_visible_node(snapshot: &A11ySnapshot, id: NodeId) -> Option<&A11yNode> {
    snapshot
        .node(id)
        .filter(|n| !n.states.contains(States::INACCESSIBLE))
}

fn push_target(
    id: NodeId,
    root: NodeId,
    elements: &BTreeMap<NodeId, OwnedObj>,
    view: Id,
    name: &'static str,
    posts: &mut Vec<(OwnedObj, &'static str)>,
) {
    let raw = if id == root {
        view
    } else {
        elements.get(&id).map_or(crate::objc::NIL, OwnedObj::as_ptr)
    };
    if !raw.is_null() {
        // SAFETY: `raw` is either the live `OFWView` or a live retained `OFAccessibilityElement`.
        posts.push((unsafe { retain_owned(raw) }, name));
    }
}

#[cfg(test)]
#[path = "notify_tests.rs"]
mod tests;
