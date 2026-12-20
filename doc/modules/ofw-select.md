# ofw-select

`wallet/crates/ofw-select` chooses inputs for the wallet's one-key Taproot descriptor. It
uses no I/O, clock, randomness or dependencies. The same wallet snapshot, recipients and
policy give the same result.

## Supplying a payment

The wallet supplies each coin's outpoint, satoshis, freeze flag and confirmation state.
Use the transaction ID bytes in wire order. The wallet checks ownership, maturity and
availability before calling the selector. A repeated outpoint is an error. Individual
amounts, the input pool total, the sum of recipients and the required funds must each fit
the 21 million BTC limit. A hypothetical change fee above the cap rules out change only.
The selector checks the whole input list before applying filters.

For each recipient supply the amount and the actual scriptPubKey's class and byte length,
without its length prefix. `Script::Witness` means a native witness program.
`Script::Legacy` includes pay-to-script-hash. Equal lengths can have different dust limits.
The wallet retains the script bytes, validates them and matches them to the result by index.
This API covers spendable recipients. The selector limits the final transaction to
`MAX_STANDARD_TX_WEIGHT` (400,000 WU), including any change. Manual picks cannot exceed
this limit. Automatic search skips overweight subsets. If no prefix fits, the wallet
gets `Error::TooLarge`. The selector refuses overweight change instead of paying that
value as a fee. The separate `transaction_weight` calculator can measure larger transactions.

- `manual` keeps pick order and accepts small and unconfirmed inputs. It checks for
  duplicates, invalid amounts, invalid recipients and overweight transactions before
  reporting frozen picks. `Error::Frozen` lists all frozen outpoints in pick order,
  even for a shortfall. The send view can offer to unfreeze those coins together and retry.
- `automatic` tries branch-and-bound and falls back to largest first.
- `send_max` compares the net payment for each input count, using the largest coins first.
  The wider count at input 253 can reduce the payment. Later coins can cover that cost.
  The largest net payment wins. Ties favor fewer inputs. The payment must meet the dust limit.
  This mode never adds change. It stops at the weight limit and leaves the smallest coins
  behind. `skipped_inputs` counts eligible coins omitted for weight or payout. Other modes
  report zero.

Automatic selection and send max skip frozen inputs. `Policy::ConfirmedOnly` excludes
unconfirmed coins. `Policy::IncludeUnconfirmed` admits them. Both modes exclude coins
whose value is at most the fee for a single key-path input at the requested rate.

`Error::Insufficient` gives the missing satoshis for the current input count, including the
fee without change. An empty set uses one input for that estimate. Adding another input
can raise the fee. For send max the required payment is the recipient's dust floor.

## Fees and weight

The wallet supplies an integer rate of 1 to 10,000,000 satoshis per 1,000 virtual bytes.
`MAX_SANE_FEERATE_SAT_PER_KVB` matches the wallet limit for untrusted estimates.
The selector rejects rates outside this range. Like
[ofw-wallet](ofw-wallet.md), the selector rounds total weight up to whole virtual bytes,
then rounds the resulting fee up to whole satoshis. It uses a checked 128-bit product.
Four weight units (WU) make one virtual byte.

| Part | Weight calculation |
| --- | --- |
| Overhead | 42 WU for version, locktime, two one-byte counts and the SegWit marker and flag |
| Key-path input | 41 stripped bytes × 4 plus a witness count, a length and a 64-byte default-sighash signature, or 230 WU |
| Output | Four times the sum of 8 amount bytes, the CompactSize script length and the script bytes |
| P2TR output | 43 bytes × 4, or 172 WU |

CompactSize takes 1, 3, 5 or 9 bytes. The weight includes extra count bytes at 253,
65,536 and 4,294,967,296 inputs or outputs. Adding change can cross one of those boundaries.
One input, one P2TR recipient and change take 616 WU or 154 vB. At 1,501 sat/kvB the fee
rounds up to 232 sat. The input estimate assumes no annex and the default sighash.

## Searching

The effective value of a coin is its face value less its standalone input fee. The
selector visits higher effective values first and breaks ties by ascending outpoint.
All inputs have the same weight. An iterative depth-first search tries including a coin
before exclusion. After either choice the search adds the remaining face value to the selected total.
It drops an underfunded branch if this sum cannot pay for the next input count.

Each candidate uses the fee for its actual transaction weight. Rounding input fees
separately can overstate that fee. A changeless candidate must cover the payments and
fee. Its excess may be at most the cost of adding a change output and spending it later,
both priced at the target rate. It must also leave less than the dust floor after the
full fee with change. This second test preserves spendable change even at high fees.
The search prefers smaller excess, then fewer inputs, then the first match in search
order. A wider input count can raise the fee enough to improve an already funded match.
The search skips a branch if the required funds exceed the money cap.

The search stops at `MAX_BNB_STEPS` (100,000 candidates) or an exact one-input match.
It keeps the best match. If the search misses, the selector takes coins in the same order,
largest first. It adds more coins when dropping change would cost more than making and
spending change. If no prefix meets that limit, `Error::ExcessFee` reports the first
funded prefix's extra fee and the cost of change. Manual selection keeps the explicit
picks and reports the full extra fee. The bounded search can miss a better subset.
Validation and sorting depend on the size of the supplied pool.

## Dust and the result

Default relay dust uses 3 sat/vB times the output size plus a policy spend estimate of
67 vB for native witness and 148 vB for legacy scripts. This gives 330 sat for P2TR,
294 for P2WPKH, 540 for P2SH and 546 for P2PKH. A smaller payment returns
`Error::Dust` with its zero-based index and minimum. A node with a different dust relay
fee may apply different limits.

`Selection` includes the selected coins, method, search steps, outputs, weight, fee and
total sent to recipients. Recipients keep their order. If the remaining value covers
the full fee with change and leaves at least `P2TR_DUST`, the final output is marked
`is_change`. Otherwise the excess above the fee without change becomes `extra_fee`.
The sum of the outputs plus the actual fee equals the sum of the inputs.

- `flags.dropped_change` signals a positive `extra_fee`. An exact match leaves it clear.
- `flags.high_fee` signals an actual fee strictly above `HIGH_FEE_PERCENT` (10%) of the
  amount sent to recipients. Change is excluded. This is a warning for the send view.

Run `cargo test --offline --locked -p ofw-select` from `wallet/`. Tests compare small
searches with exhaustive subset enumeration and exercise the search limit on 40,000 coins.
