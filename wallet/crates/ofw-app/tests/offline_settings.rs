#![forbid(unsafe_code)]
use std::path::Path;

#[test]
fn settings_stays_in_the_window_without_file_socket_or_process_access() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert!(src.join("workspace/settings.rs").is_file());
    check(&src);
}
fn check(root: &Path) {
    for entry in std::fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            check(&path);
            continue;
        }
        if path.extension().is_none_or(|x| x != "rs") {
            continue;
        }
        check_source(&path);
    }
}
fn check_source(path: &Path) {
    let source = std::fs::read_to_string(path)
        .unwrap()
        .replace("std::net::IpAddr", "IpAddr");
    for token in [
        "fs::",
        "File::",
        "OpenOptions",
        "TcpStream",
        "TcpListener",
        "UdpSocket",
        "ToSocketAddrs",
        "net::",
        "process::",
        "Command::new",
        "ofw_keyslot",
        "ofw_rpc",
        "ofw_electrum",
        "ofw_ws",
    ] {
        assert!(!source.contains(token), "{path:?} uses {token}");
    }
}
