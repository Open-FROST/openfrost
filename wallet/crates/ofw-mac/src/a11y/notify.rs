//! This module posts macOS `NSAccessibility` notifications and live speech announcements.

use std::sync::atomic::{AtomicBool, Ordering};

use ofw_ui::Announcement;

use crate::a11y::map;
use crate::a11y::objc_ext::{
    ns_array, ns_dict, ns_number_i64, ns_string_autoreleased, NSAccessibilityPostNotification,
    NSAccessibilityPostNotificationWithUserInfo, NSAccessibilitySetMayContainProtectedContent,
};
use crate::objc::{class, ns_string, sel, send_id_0, AutoreleasePool, Id, YES};

const AX_ANNOUNCEMENT_REQUESTED: &str = "AXAnnouncementRequested";
const AX_ANNOUNCEMENT_KEY: &str = "AXAnnouncementKey";
const AX_PRIORITY_KEY: &str = "AXPriorityKey";
const AX_UI_ELEMENTS_KEY: &str = "AXUIElementsKey";

static PROTECTED_CONTENT_ENABLED: AtomicBool = AtomicBool::new(false);

/// `enable_protected_content` informs AppKit that elements may carry protected content flags,
/// caching only a successful `YES` result so an earlier failure can retry.
pub(crate) fn enable_protected_content() -> bool {
    enable_protected_content_with(&PROTECTED_CONTENT_ENABLED, || {
        // SAFETY: `NSAccessibilitySetMayContainProtectedContent` takes one `BOOL` flag.
        unsafe { NSAccessibilitySetMayContainProtectedContent(YES) == YES }
    })
}

fn enable_protected_content_with(flag: &AtomicBool, register: impl FnOnce() -> bool) -> bool {
    if flag.load(Ordering::Acquire) {
        return true;
    }
    if register() {
        flag.store(true, Ordering::Release);
        return true;
    }
    false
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

/// `post_notification_with_elements` posts `name` on `target` with `AXUIElementsKey` user info.
///
/// # Safety
///
/// `target` and every non-null pointer in `elements` must be live Objective-C objects.
pub(crate) unsafe fn post_notification_with_elements(target: Id, name: &str, elements: &[Id]) {
    if target.is_null() {
        return;
    }
    if elements.is_empty() {
        // SAFETY: `target` is a live Objective-C object by caller contract.
        unsafe { post_notification(target, name) };
        return;
    }
    let _pool = AutoreleasePool::new();
    let key = ns_string_autoreleased(AX_UI_ELEMENTS_KEY);
    let notif = ns_string(name);
    // SAFETY: `target` and every entry in `elements` are live Objective-C objects by contract.
    unsafe {
        let arr = ns_array(elements);
        let info = ns_dict(&[(key, arr)]);
        NSAccessibilityPostNotificationWithUserInfo(target, notif.as_ptr(), info);
    }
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
    let val_text = ns_string_autoreleased(&ofw_ui::spoken_text(&announcement.text));
    let val_prio = ns_number_i64(map::announcement_priority(announcement.priority));
    let notif = ns_string(AX_ANNOUNCEMENT_REQUESTED);
    // SAFETY: Every key and value is a live autoreleased Foundation object, and `ns_app` is live.
    unsafe {
        let info = ns_dict(&[(key_text, val_text), (key_prio, val_prio)]);
        NSAccessibilityPostNotificationWithUserInfo(ns_app, notif.as_ptr(), info);
    }
}

#[cfg(test)]
#[path = "notify_fixtures.rs"]
mod fixtures;

#[cfg(test)]
#[path = "notify_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "notify_diff_tests.rs"]
mod diff_tests;

#[cfg(test)]
#[path = "notify_role_tests.rs"]
mod role_tests;
