//! This module bridges `ofw-ui` accessibility snapshots to macOS `NSAccessibility` and VoiceOver.

pub mod map;
pub(crate) mod tree;

#[cfg(target_os = "macos")]
mod action_tokens;
#[cfg(target_os = "macos")]
mod actions;
#[cfg(target_os = "macos")]
mod allowed;
#[cfg(target_os = "macos")]
mod bridge;
#[cfg(target_os = "macos")]
mod bridge_alloc;
#[cfg(target_os = "macos")]
mod bridge_sync;
#[cfg(target_os = "macos")]
mod bridge_target;
#[cfg(target_os = "macos")]
mod canvas;
#[cfg(target_os = "macos")]
mod custom_action;
#[cfg(target_os = "macos")]
mod element;
#[cfg(target_os = "macos")]
mod element_set;
#[cfg(target_os = "macos")]
mod element_state;
#[cfg(target_os = "macos")]
mod headless;
#[cfg(target_os = "macos")]
mod notify;
#[cfg(target_os = "macos")]
mod notify_sel;
#[cfg(target_os = "macos")]
mod notify_state;
#[cfg(target_os = "macos")]
mod objc_ext;
#[cfg(target_os = "macos")]
mod runtime;
#[cfg(target_os = "macos")]
mod table;
#[cfg(target_os = "macos")]
mod table_item;
#[cfg(target_os = "macos")]
mod text;
#[cfg(target_os = "macos")]
mod text_geom;
#[cfg(target_os = "macos")]
mod value;

#[cfg(target_os = "macos")]
pub(crate) use bridge::A11yBridge;
#[cfg(target_os = "macos")]
pub(crate) use bridge_sync::{
    lock_teardown_live_state, sync_after_frame, sync_live_state, teardown_live_state,
};
#[cfg(target_os = "macos")]
pub(crate) use canvas::register_canvas_methods;
#[cfg(target_os = "macos")]
pub use headless::HeadlessA11y;
#[cfg(target_os = "macos")]
pub(crate) use notify::{enable_protected_content, post_announcement};
