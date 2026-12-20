mod common;

use common::{coin, pay, rate};
use ofw_select::bump::{rbf, Bump, BumpError, Original, TxFee};
use ofw_select::{transaction_weight, Coin, Error, Recipient, Script};

fn replace(len: u64, frozen: bool, available: &[Coin]) -> Result<Bump, BumpError> {
    let input = Coin {
        frozen,
        ..coin(0, 1_454)
    };
    let payment = Recipient {
        script: Script::Witness(len),
        ..pay(1_000)
    };
    // The original pays 124 sat and has exactly 330 sat in change.
    let old = Original {
        recipient_sigops: 0,
        inputs: &[input],
        recipients: &[payment],
        tx: TxFee {
            fee: 124,
            weight: transaction_weight(1, &[payment], true)?,
        },
    };
    rbf(old, &[], available, rate(5_000), rate(100))
}

#[test]
fn dropping_change_must_leave_at_least_sixty_five_stripped_bytes() {
    for frozen in [false, true] {
        assert_eq!(
            replace(4, frozen, &[]),
            Err(BumpError::Selection(Error::TooSmall))
        );
    }
    let exact = replace(5, false, &[]).unwrap();
    assert_eq!((exact.weight, exact.fee), (328, 454));
    assert_eq!(exact.outputs.len(), 1);
}

#[test]
fn a_confirmed_top_up_can_rescue_a_short_replacement() {
    let paid = replace(4, false, &[coin(1, 1_000)]).unwrap();
    assert_eq!(paid.added_inputs, 1);
    assert_eq!((paid.weight, paid.fee), (726, 910));
    assert_eq!(paid.outputs[1].value, 544);
    assert!(paid.outputs[1].is_change);
}

#[test]
fn an_original_below_the_stripped_minimum_is_already_invalid() {
    for frozen in [false, true] {
        let old = Original {
            recipient_sigops: 0,
            inputs: &[Coin {
                frozen,
                ..coin(0, 1_081)
            }],
            recipients: &[Recipient {
                script: Script::Witness(4),
                ..pay(1_000)
            }],
            tx: TxFee {
                fee: 81,
                weight: 324,
            },
        };
        for extra in [&[][..], &[coin(1, 1_000)][..]] {
            let got = rbf(old, &[], extra, rate(1_000), rate(100));
            assert_eq!(got, Err(BumpError::Selection(Error::TooSmall)));
        }
    }
}
