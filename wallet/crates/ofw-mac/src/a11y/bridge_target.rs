//! This module revalidates planned accessibility notification targets outside `STATE` borrows.

use ofw_ui::{A11ySnapshot, NodeId, Role};

use crate::a11y::bridge::{PlannedPost, PostTarget};
use crate::a11y::tree::{effective_focus, EffectiveTree};
use crate::a11y::value::is_secure_notification_name;
use crate::app::{try_with_state, AppState};
use crate::objc::{class, sel, send_id_0, Id, OwnedObj};

const AX_FOCUSED_CHANGED: &str = "AXFocusedUIElementChanged";

/// `TargetLookup` says whether to deliver one planned post, skip only it, or abort the whole plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TargetLookup {
    Live(Id),
    Skip,
    Abort,
}

/// `StateLookup` is the answer found under the `STATE` borrow. `NSApplication` is looked up only
/// after the borrow ends.
enum StateLookup {
    Found(TargetLookup),
    Application,
}

/// `resolve_live_target` re-checks `post` against the live snapshot just before delivery. A stale
/// host, sync generation or lock aborts the plan; a post the live tree no longer allows is skipped.
pub(crate) fn resolve_live_target(
    host_gen: u64,
    sync_gen: u64,
    allow_when_locked: bool,
    post: &PlannedPost,
) -> TargetLookup {
    let lookup = try_with_state(|s| {
        let snap = live_snapshot(s, host_gen, sync_gen, allow_when_locked)?;
        let tree = EffectiveTree::build(&snap);
        if !post_allowed(&snap, &tree, post) {
            return Some(StateLookup::Found(TargetLookup::Skip));
        }
        Some(match post.target {
            PostTarget::View => StateLookup::Found(live_or_skip(s.view)),
            PostTarget::Application => StateLookup::Application,
            PostTarget::Node(id) => StateLookup::Found(live_or_skip(s.a11y.element(id))),
        })
    })
    .flatten();
    match lookup {
        Some(StateLookup::Found(found)) => found,
        Some(StateLookup::Application) => {
            // SAFETY: `NSApplication.sharedApplication` returns the shared `NSApplication` or nil.
            let app = unsafe { send_id_0(class(c"NSApplication"), sel(c"sharedApplication")) };
            live_or_skip(app)
        }
        None => TargetLookup::Abort,
    }
}

/// `resolve_user_info_objs` retains the live elements for `ids` that the effective tree still
/// contains, or returns nothing when the plan went stale.
pub(crate) fn resolve_user_info_objs(
    host_gen: u64,
    sync_gen: u64,
    allow_when_locked: bool,
    ids: &[NodeId],
) -> Vec<OwnedObj> {
    let raw_ptrs: Vec<Id> = try_with_state(|s| {
        let snap = live_snapshot(s, host_gen, sync_gen, allow_when_locked)?;
        let tree = EffectiveTree::build(&snap);
        let live = ids.iter().filter(|&&id| tree.contains(id));
        Some(
            live.map(|&id| s.a11y.element(id))
                .filter(|p| !p.is_null())
                .collect(),
        )
    })
    .flatten()
    .unwrap_or_default();
    raw_ptrs
        .into_iter()
        // SAFETY: Each pointer is a live `OFAccessibilityElement` cached by `STATE` on main thread.
        .map(|ptr| unsafe { OwnedObj::retain(ptr) })
        .collect()
}

fn live_snapshot(
    state: &AppState,
    host_gen: u64,
    sync_gen: u64,
    allow_when_locked: bool,
) -> Option<A11ySnapshot> {
    let current =
        state.window_open && state.host_gen == host_gen && state.a11y.sync_gen() == sync_gen;
    let snap = current.then(|| state.app.a11y_snapshot())?;
    (!snap.locked || allow_when_locked).then_some(snap)
}

/// `post_allowed` reports whether `post` still fits the live tree: node targets must be exposed,
/// secure fields never announce their content, and focus posts must name the live focus.
pub(crate) fn post_allowed(snap: &A11ySnapshot, tree: &EffectiveTree, post: &PlannedPost) -> bool {
    let focus_post = post.name == AX_FOCUSED_CHANGED;
    match post.target {
        PostTarget::View => true,
        PostTarget::Application => !focus_post || effective_focus(snap).is_none(),
        PostTarget::Node(id) => {
            let Some(node) = snap.node(id).filter(|_| tree.contains(id)) else {
                return false;
            };
            let secure =
                node.role == Role::SecureTextField && is_secure_notification_name(post.name);
            !secure && (!focus_post || effective_focus(snap) == Some(id))
        }
    }
}

fn live_or_skip(raw: Id) -> TargetLookup {
    if raw.is_null() {
        TargetLookup::Skip
    } else {
        TargetLookup::Live(raw)
    }
}

#[cfg(test)]
#[path = "bridge_target_tests.rs"]
mod tests;
