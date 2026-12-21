#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use ofw_app::{fixtures, AddressState, Chain, Issuance, IssueError};

#[test]
fn same_label_always_creates_a_new_request_and_reopening_is_explicit() {
    let mut book = Issuance::default();
    assert_eq!(book.highest_issued(Chain::Receive), None);
    let first = book.open("Rent").unwrap().clone();
    let second = book.open("Rent").unwrap().clone();
    assert_eq!((first.index, second.index), (0, 1));
    assert_ne!(first.address, second.address);
    assert_ne!(first.request_id, second.request_id);
    assert_eq!(book.reopen(first.request_id.unwrap()), Some(&first));
    assert_eq!(book.open_requests().count(), 2);
    assert_eq!(book.highest_issued(Chain::Receive), Some(1));
    assert_eq!(book.highest_issued(Chain::Change), None);
}

#[test]
fn seeing_a_payment_twice_cannot_reopen_or_count_a_replacement_as_reuse() {
    let mut book = Issuance::default();
    let row = book.open("Invoice").unwrap().clone();
    let id = row.request_id.unwrap();
    assert!(book.mark_paid(row.index));
    assert!(!book.mark_paid(row.index));
    assert!(!book.mark_paid(500));
    assert_eq!(book.open_requests().count(), 0);
    assert!(book.reopen(id).is_none());
    assert_eq!(
        book.get(Chain::Receive, row.index).unwrap().state,
        AddressState::Used
    );
    let restored = book.clone();
    assert!(restored.reopen(id).is_none());
    assert_eq!(book.open("Invoice").unwrap().index, row.index + 1);
}

#[test]
fn invalid_labels_consume_no_indexes() {
    let mut book = Issuance::default();
    for label in ["", "   ", "\n\t", "\u{202e}", &"x".repeat(500)] {
        assert_eq!(book.open(label), Err(IssueError::Label));
    }
    assert_eq!(book.open("Office").unwrap().index, 0);
}

#[test]
fn every_address_and_request_is_unique_through_fixture_exhaustion() {
    let mut book = fixtures::normal().issuance;
    let mut addresses = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let change = book.highest_issued(Chain::Change);
    for row in book.addresses() {
        assert!(addresses.insert(row.address));
        if let Some(id) = row.request_id {
            assert!(ids.insert(id));
        }
    }
    let mut next = book.highest_issued(Chain::Receive).unwrap() + 1;
    while let Ok(row) = book.open("Savings") {
        assert_eq!(row.index, next);
        assert!(addresses.insert(row.address));
        assert!(ids.insert(row.request_id.unwrap()));
        assert!(book.mark_paid(next));
        next += 1;
    }
    assert!(next > 1_000);
    assert_eq!(book.open("Debt"), Err(IssueError::Exhausted));
    assert_eq!(book.highest_issued(Chain::Receive), Some(next - 1));
    assert_eq!(book.highest_issued(Chain::Change), change);
}

#[test]
fn fixtures_include_matching_retired_outputs_and_open_requests() {
    assert_eq!(fixtures::empty().issuance.addresses().count(), 0);
    for w in [fixtures::normal(), fixtures::hostile()] {
        let book = w.issuance;
        assert!(book.open_requests().count() >= 2);
        assert!(book.highest_issued(Chain::Change).is_some());
        let mut outputs = book.addresses().filter(|a| a.state != AddressState::Open);
        for coin in w.coins {
            let row = outputs.next().unwrap();
            assert_eq!(row.label, coin.label);
            assert_eq!(row.reuse, coin.reuse);
            assert_eq!(row.state == AddressState::Reused, coin.reuse.is_some());
            assert!(row.address.starts_with("tb1p"));
            assert_eq!(row.address.len(), 62);
        }
        assert!(outputs.next().is_none());
    }
}

#[test]
fn only_an_open_request_can_make_a_payment_link() {
    let mut book = Issuance::default();
    let entry = book.open("Private & ?label=Office").unwrap().clone();
    let id = entry.request_id.unwrap();
    assert_eq!(
        book.payment_uri(id),
        Some(format!("bitcoin:{}", entry.address))
    );
    assert!(book.mark_paid(entry.index));
    assert!(book.payment_uri(id).is_none());
    assert!(book.confirm(entry.index));
    assert!(book.get(Chain::Receive, entry.index).unwrap().confirmed);
    assert!(!book.mark_paid(entry.index));
    assert!(book.payment_uri(id).is_none());
}

#[test]
fn a_request_id_belongs_only_to_its_original_issuance() {
    let mut book = Issuance::default();
    let id = book.open("Alice").unwrap().request_id.unwrap();
    let mut fork = book.clone();
    assert!(fork.reopen(id).is_some());
    let other = book.open("same").unwrap().request_id.unwrap();
    let branch = fork.open("same").unwrap().request_id.unwrap();
    assert!(fork.payment_uri(other).is_none());
    assert!(book.payment_uri(branch).is_none());
    book.mark_paid(0);
    let mut foreign = Issuance::default();
    foreign.open("Bob").unwrap();
    assert!(foreign.reopen(id).is_none());
    assert!(foreign.payment_uri(id).is_none());
}
