//! This module bridges `ofw-ui` accessibility snapshots to macOS `NSAccessibility` and VoiceOver.

pub mod map;
mod notify_state;
mod tree;
mod value;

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
pub(crate) use bridge::A11yBridge;
#[cfg(target_os = "macos")]
pub(crate) use bridge_sync::{sync_live_state, teardown_live_state};
#[cfg(target_os = "macos")]
pub(crate) use canvas::register_canvas_methods;
#[cfg(target_os = "macos")]
pub use headless::HeadlessA11y;
#[cfg(target_os = "macos")]
pub(crate) use notify::{enable_protected_content, post_announcement};
