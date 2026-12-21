//! Open the wallet window on deterministic signet data.
#![forbid(unsafe_code)]

#[cfg(target_os = "macos")]
fn main() {
    use ofw_app::{fixtures, wallet, MIN_SIZE, TITLE};
    ofw_mac::run(wallet(fixtures::normal()), TITLE, MIN_SIZE);
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("The wallet window requires macOS.");
}
