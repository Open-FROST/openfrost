use super::*;

fn snapshot(
    mut scan: impl FnMut() -> Result<Vec<PortInfo>, Error>,
) -> Result<Vec<PortInfo>, Error> {
    // A device can appear or vanish while IOKit walks the registry.
    const RETRIES: usize = 2;
    for _ in 0..RETRIES {
        match scan() {
            Err(Error::ScanInvalidated) => continue,
            result => return result,
        }
    }
    scan()
}

#[test]
fn a_transient_scan_invalidation_allows_a_fresh_snapshot() {
    let mut scans = [Err(Error::ScanInvalidated), Ok(Vec::new())].into_iter();
    assert!(snapshot(|| scans.next().unwrap()).unwrap().is_empty());
    assert_eq!(scans.len(), 0);
    let mut scans = [Err(Error::ScanLimit), Ok(Vec::new())].into_iter();
    assert!(matches!(
        snapshot(|| scans.next().unwrap()),
        Err(Error::ScanLimit)
    ));
    assert_eq!(scans.len(), 1);
}

#[test]
fn repeated_invalidation_ends_the_native_scan_test() {
    let mut attempts = 0;
    let result = snapshot(|| {
        attempts += 1;
        assert!(attempts <= 3);
        Err(Error::ScanInvalidated)
    });
    assert!(matches!(result, Err(Error::ScanInvalidated)));
    assert_eq!(attempts, 3);
}

#[test]
fn native_enumeration_gives_distinct_ordered_callout_paths() {
    let ports = snapshot(list_ports).unwrap();
    assert!(ports.windows(2).all(|pair| pair[0].path < pair[1].path));
    for port in ports {
        assert_eq!(port.path.parent(), Some(Path::new("/dev")));
    }
}
