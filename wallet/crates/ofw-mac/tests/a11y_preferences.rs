#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod common;

#[cfg(target_os = "macos")]
#[path = "a11y_preferences/mod.rs"]
mod mac;

#[cfg(target_os = "macos")]
fn main() {
    mac::run();
}
