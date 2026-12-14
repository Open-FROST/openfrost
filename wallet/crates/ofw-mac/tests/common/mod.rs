//! Shared test widgets and hosts for `ofw-mac` key-down integration tests.

#![allow(dead_code)]

#[cfg(target_os = "macos")]
pub mod a11y_ax;
#[cfg(target_os = "macos")]
pub mod a11y_hard_widgets;
#[cfg(target_os = "macos")]
pub mod a11y_iso_widgets;
#[cfg(target_os = "macos")]
pub mod a11y_main;
#[cfg(target_os = "macos")]
pub mod a11y_objc;
#[cfg(target_os = "macos")]
pub mod a11y_sem_text;
#[cfg(target_os = "macos")]
pub mod a11y_sem_widgets;
#[cfg(target_os = "macos")]
pub mod a11y_text_mock;
#[cfg(target_os = "macos")]
pub mod a11y_widgets;
pub mod host;
#[cfg(target_os = "macos")]
pub mod ns_keys;
pub mod probe;
pub mod role_node;
#[cfg(target_os = "macos")]
pub mod runner_args;
pub mod sink;
