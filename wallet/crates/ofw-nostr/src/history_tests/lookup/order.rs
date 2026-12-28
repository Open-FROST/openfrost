use super::*;

#[test]
fn an_out_of_order_creation_prevents_a_duplicate_after_an_empty_retry() {
    let c = lobby();
    let mut s = Script::new(&c);
    let creation = signed(40, 1, "creation");
    s.connect(0);
    s.event(0, &outer(&c, &signed(1, 2, ""), 5));
    s.event(0, &outer(&c, &creation, 6));
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Newer)));
    s.read.tick(DEADLINE);
    let batch = s.finish();
    assert!(!batch.complete());
    let mut lookup = Lookup::new(&c, None).unwrap();
    assert!(lookup.start(START, 1));
    lookup.finish(&batch, START).unwrap();
    assert!(lookup.start(DEADLINE, 2));
    lookup.finish(&complete(&c, None), DEADLINE).unwrap();
    assert_eq!(lookup.decision(), Decision::Use(creation.id()));
    assert_eq!(batch.events().len(), 2);
}

#[test]
fn a_creation_beyond_until_stays_out_of_the_batch() {
    let c = lobby();
    let mut s = Script::new(&c);
    s.connect(0);
    s.event(0, &outer(&c, &signed(1, 2, ""), 5));
    s.end(0);
    s.event(0, &outer(&c, &signed(40, 1, "outside"), 6));
    assert_eq!(s.read.status(0), Some(Status::Failed(Fault::Newer)));
    s.read.tick(DEADLINE);
    assert_eq!(s.finish().events().len(), 1);
}
