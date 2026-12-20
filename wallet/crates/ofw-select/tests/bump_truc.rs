mod common;
#[path = "common/pending.rs"]
mod pending;

use common::{coin, pay, rate};
use ofw_select::bump::{cpfp, Bump, BumpError, BumpKind, Parent, TxFee, TxVersion};

fn parent() -> Parent {
    Parent {
        version: TxVersion::V3,
        tx: TxFee {
            fee: 154,
            weight: 616,
        },
        vbytes: 154,
    }
}

fn child(parent: Parent, target: u64) -> Result<Bump, BumpError> {
    let extras: Vec<_> = (1..=16).map(|i| coin(i, 1_000)).collect();
    cpfp(
        parent,
        pending::coin(0, pay(330).value),
        &extras,
        rate(target),
        rate(100),
    )
}

#[test]
fn a_version_three_parent_cannot_fund_a_1031_vbyte_child() {
    assert_eq!(child(parent(), 13_500), Err(BumpError::TrucChildTooLarge));
}

#[test]
fn a_version_three_child_can_use_the_last_input_below_the_limit() {
    let got = child(parent(), 13_300).unwrap();
    assert_eq!(
        got.kind,
        BumpKind::Child {
            version: TxVersion::V3
        }
    );
    assert_eq!((got.inputs.len(), got.weight, got.fee), (16, 3_894, 14_849));
    assert_eq!(got.rate.vbytes, 154 + 974);
}

#[test]
fn older_parents_can_fund_a_larger_version_two_child() {
    for version in [TxVersion::V1, TxVersion::V2] {
        let got = child(
            Parent {
                version,
                ..parent()
            },
            13_500,
        )
        .unwrap();
        assert_eq!(
            got.kind,
            BumpKind::Child {
                version: TxVersion::V2
            }
        );
        assert_eq!((got.weight, got.fee), (4_124, 15_844));
    }
}

#[test]
fn the_version_three_parent_limit_uses_mempool_size() {
    let mut parent = Parent {
        vbytes: 10_000,
        tx: TxFee {
            fee: 1_000,
            weight: 40_000,
        },
        ..parent()
    };
    assert!(child(parent, 100).is_ok());
    parent.vbytes += 1;
    assert_eq!(child(parent, 100), Err(BumpError::InvalidParentSize));
}

#[test]
fn exceeding_the_version_three_limit_without_funding_keeps_the_shortfall() {
    // 16 inputs leave 256 sat after fees. The 17th still cannot fund the return.
    let extras: Vec<_> = (1..=16)
        .map(|i| coin(i, if i == 16 { 800 } else { 1_000 }))
        .collect();
    let got = cpfp(
        parent(),
        pending::coin(0, 330),
        &extras,
        rate(13_500),
        rate(100),
    );
    assert_eq!(got, Err(BumpError::OutputTooSmall { shortfall: 74 }));
}
