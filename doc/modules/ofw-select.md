# ofw-select

`wallet/crates/ofw-select` chooses inputs for the wallet's one-key Taproot descriptor. It
uses no I/O, clock, randomness or dependencies. The same wallet snapshot, recipients and
policy give the same result.

## Inputs

The wallet supplies each coin's outpoint, satoshis, freeze flag and confirmation state.
Use the transaction ID bytes in wire order. The wallet checks ownership, maturity and
availability before calling the selector. A repeated outpoint is an error. Individual
amounts, the input pool total, the sum of recipients and the required funds must each fit
the 21 million BTC limit. A hypothetical change fee above the cap rules out change only.
The selector checks the whole input list before applying filters.

Supply each amount and the actual scriptPubKey's class and byte length.
Exclude the length prefix. `Script::Witness` means a native witness program.
`Script::Legacy` includes pay-to-script-hash. Equal lengths can have different dust limits.
The wallet retains the script bytes, validates them and matches them to the result by index.
This API covers spendable recipients. The selector limits the final transaction to
`MAX_STANDARD_TX_WEIGHT` (400,000 WU), including any change. Manual picks cannot exceed
this limit. Automatic search skips overweight subsets. If the payment requires more
weight, the selector returns `Error::TooLarge`. This error also prevents a spendable
change output from becoming an extra fee.

The final transaction needs at least `MIN_STANDARD_TX_STRIPPED_BYTES` (65 bytes)
without witness data. One input and a single four-byte output script give only 64 bytes.
Automatic selection can add another input or return spendable change.
The selector returns `Error::TooSmall` for a funded payment below the minimum.
The `transaction_weight` calculator can measure transactions outside both size limits.

## Modes

- `manual` keeps pick order and accepts small and unconfirmed inputs. It checks for
  duplicates, invalid amounts, invalid recipients and invalid transaction sizes before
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
unconfirmed coins. `Policy::IncludeUnconfirmed` accepts unconfirmed coins. Both modes
exclude coins worth at most the fee for a single key-path input at the requested rate.

`Error::Insufficient` gives the missing satoshis, including the fee without change.
Manual selection uses the selected input count. Automatic selection reports the smallest
shortfall among eligible prefixes that fit the limits. An empty set uses one input for
the estimate. For send max the required payment is the recipient's dust floor.

Automatic selection checks the weight and money limits for one input first.
If a later fee pushes the required total above the money limit, the selector stops
adding inputs. If the coins can fund the payment only above the weight limit,
the selector returns `Error::TooLarge`. If even those coins fall short, the
selector reports the best shortfall within the limits.

## Fees and weight

The wallet supplies an integer rate of 1 to 10,000,000 satoshis per 1,000 virtual bytes.
`MAX_SANE_FEERATE_SAT_PER_KVB` matches the wallet limit for untrusted estimates.
The selector rejects rates outside this range.
The selector and [ofw-wallet](ofw-wallet.md) round total weight up to whole virtual bytes.
Both then round the fee up to whole satoshis. The selector checks the 128-bit product.
Four weight units (WU) make one virtual byte.

| Part | Weight |
| --- | --- |
| Overhead | Version, locktime, two one-byte counts and the SegWit marker and flag use 42 WU. |
| Key-path input | The 41 stripped bytes use 164 WU. The witness count, length and 64-byte default signature bring the total to 230 WU. |
| Output | Each byte of the 8-byte amount, CompactSize length and script costs 4 WU. |
| P2TR output | The 43 bytes cost 172 WU. |

CompactSize takes 1, 3, 5 or 9 bytes. The weight includes extra count bytes at 253,
65,536 and 4,294,967,296 inputs or outputs. Adding change can cross one of those boundaries.
One input, one P2TR recipient and change take 616 WU or 154 vB. At 1,501 sat/kvB the fee
rounds up to 232 sat. The input estimate assumes no annex and the default sighash.

## Search

The effective value of a coin is its face value less its standalone input fee. The
selector visits higher effective values first and breaks ties by ascending outpoint.
All inputs have the same weight. An iterative depth-first search tries each coin before
skipping that coin. For either choice the search adds the remaining face value to the
selected total. It drops an underfunded branch if this sum cannot cover the next input count.

Each candidate uses the fee for its actual transaction weight. Rounding input fees
separately can overstate that fee. A changeless candidate must cover the payments and
fee. The selector prices a change output and a future spend at the target rate.
Their combined cost limits the excess. A changeless match must leave less than the
dust floor after the full fee with change. This test preserves spendable change even
at high rates.
The search prefers smaller excess, then fewer inputs, then the first match in search
order. A wider input count can raise the fee enough to improve an already funded match.
Only the first increase at input 253 fits the weight limit. The search checks that
enough coins remain and that 253 inputs fit the weight and money limits. It prices
the cheapest way to reach that count. If even those coins leave too much excess,
the search skips the extension.

The search stops at `MAX_BNB_STEPS` (100,000 candidates) or an exact one-input match.
It keeps the best match. If the search misses, the selector takes coins in the same order,
largest first. It adds more coins when dropping change would cost more than making and
spending change. If all funded prefixes within the size limits exceed that cost, the
selector returns `Error::ExcessFee`. The error gives the first such prefix's extra fee
and the cost of change. A later prefix that exceeds the weight limit only when
it adds change preserves that first error. Manual selection keeps the explicit
picks and reports the full extra fee. The bounded search can miss a better subset.
Validation and sorting depend on the size of the supplied pool.

## Dust and the result

The default dust calculation adds a spend estimate to the output size.
It adds 67 vB for native witness scripts and 148 vB for legacy scripts.
It multiplies the sum by 3 sat/vB. This gives 330 sat for P2TR,
294 for P2WPKH, 540 for P2SH and 546 for P2PKH. A smaller payment returns
`Error::Dust` with its zero-based index and minimum. A node with a different dust relay
fee may apply different limits.

`Selection` includes the selected coins, method, search steps, outputs, weight, fee and
total sent to recipients. Recipients keep their order. The selector adds change if the
full fee with change leaves at least `P2TR_DUST`. It marks the final output with
`is_change`. Otherwise the excess above the fee without change becomes `extra_fee`.
The sum of the outputs plus the actual fee equals the sum of the inputs.

- `flags.dropped_change` signals a positive `extra_fee`. An exact match leaves it clear.
- `flags.high_fee` signals an actual fee strictly above `HIGH_FEE_PERCENT` (10%) of the
  amount sent to recipients. The comparison excludes change.

## Fee bumps

The `bump` module works from a wallet snapshot. The wallet supplies the real scripts,
checks ownership and identifies the transactions a replacement would evict. The caller
checks the current node policy before broadcast. Both calculations validate the
transaction details and size limits before reporting frozen coins. A valid shortfall
still reports frozen required inputs in their original order.

### Replacement

`bump::rbf` accepts an `Original`, the evicted descendants, additional coins, a target
rate and an incremental relay rate. Supply each `Descendant` once with its fee,
signed weight and virtual size from the node's mempool entry. Include all original
inputs and the fee and weight of the full signed transaction. List the original recipients
in order and omit the wallet's change. The selector infers any P2TR change from the
balance and checks the original weight and the 65-byte minimum stripped size.

Set `Original::recipient_sigops` from the actual recipient scripts. Sum the legacy
signature operations before witness scaling. Count CHECKSIG and CHECKSIGVERIFY as
one each and CHECKMULTISIG and CHECKMULTISIGVERIFY as 20 each. Ignore pushed
data. Native witness outputs and Taproot key-path inputs contribute zero.
The selector multiplies this count by four for the sigop cost, limited to 16,000.
It uses the larger of the signed weight and 20 times the sigop cost, then rounds
up to whole virtual bytes. This follows [Core 30.0's virtual size calculation](https://github.com/bitcoin/bitcoin/blob/v30.0/src/policy/policy.cpp#L345-L348).
The reported weight remains the signed weight.

A frozen original input blocks replacement. Required inputs and additional coins must
have distinct outpoints. The wallet reuses each recipient script at its original index.

The selector spends change first. It keeps change when the new output can pay its
fee and still reach 330 sat. Otherwise it recalculates the fee without change. It
adds confirmed coins only to cover a shortfall, meet the 65-byte minimum after
dropping change or reduce the actual fee.

The selector checks the smallest sufficient coin and the largest coin before
searching subsets within `MAX_BNB_STEPS`. This compares dropping a remainder
with keeping change even if the search runs out of steps. It prefers lower fees,
then fewer inputs. It stops extending a
funded subset when another input cannot save money. An automatic top-up cannot
drop more than the cost of making and spending change. A replacement using only
its original inputs reports any dropped remainder. If the search misses, the
selector uses the same largest-first fallback as an ordinary payment. It tries
a smaller last coin if change would exceed the weight limit. A later size or
money limit preserves the first excess fee. An unaffordable overweight prefix
leaves the smallest shortfall at a standard size. A hypothetical change cost
above the money limit cannot invalidate a funded payment.

The selector takes the highest of three fee requirements for the actual replacement size.

- The fee must reach the target rate.
- The fee must cover the sum of evicted fees plus the incremental relay charge.
- The rate must strictly exceed each eviction's exact fee per virtual byte and
  its rate rounded down to whole sat/kvB. The selector rounds each size up to
  whole virtual bytes and charges at least the next whole sat/kvB, rounding the
  fee up. It also beats the original payment's fee per adjusted weight unit.

The [Bitcoin Core 30.0 policy defaults](https://bitcoincore.org/en/releases/30.0/#policy)
set the incremental rate to 100 sat/kvB. Use `DEFAULT_INCREMENTAL_RELAY_SAT_PER_KVB`
with `FeeRate::from_sat_per_kvb` unless the node sets a different rate.
The [replacement rules](https://github.com/bitcoin/bitcoin/blob/v30.0/doc/policy/mempool-replacements.md)
limit this calculation to 100 evictions, including the original payment. This wallet also
compares descendant rates. [Bitcoin Core 31.0](https://bitcoincore.org/en/releases/31.0/#mempool)
checks the mempool fee-rate diagram. The snapshot cannot predict node acceptance.

### Child pays for parent

`bump::cpfp` takes a `Parent`, one unconfirmed wallet coin from that parent,
additional coins, a package target rate and a child minimum relay rate.
Supply the parent's version, fee, signed weight and mempool entry's virtual size.
Signature operations can raise this size. A size below the rounded weight in
virtual bytes returns `BumpError::InvalidParentSize`.

Build the child with the version in `BumpKind::Child`. A version 1 or 2 parent
gets a version 2 child. A version 3 parent requires a version 3 child.
[Core 30.0's TRUC policy](https://github.com/bitcoin/bitcoin/blob/v30.0/src/policy/truc_policy.h#L19-L44)
limits that parent to 10,000 vB and its child to 1,000 vB. A larger version 3
parent returns `BumpError::InvalidParentSize`. A funded child above its limit
returns `BumpError::TrucChildTooLarge`.

The child spends the parent coin first. A frozen or confirmed parent coin blocks this
operation. The caller provides a fresh P2TR address for the single wallet output.
The parent fee, its wallet output and all additional coins together must fit
the 21 million BTC supply limit, even if the child needs no additional coins.

The selector adds the parent's mempool size to the child's rounded virtual size.
It multiplies that sum by the target rate, rounds the result up and subtracts the parent
fee. The child pays at least its own minimum relay fee. The
[Bitcoin Core 30.0 defaults](https://bitcoincore.org/en/releases/30.0/#policy)
set `DEFAULT_MIN_RELAY_SAT_PER_KVB` to 100 sat/kvB.

The child must leave at least 330 sat for the wallet. If necessary, the selector adds
confirmed coins in largest-first order and recalculates the fee after each addition.
Supply an empty list to restrict the child to the parent coin. The calculation covers
one parent and one child. Together they must fit the
[101,000 vB ancestor limit](https://github.com/bitcoin/bitcoin/blob/v30.0/src/policy/policy.h).
A larger package returns `BumpError::PackageTooLarge`. These two transactions fit
the 25-transaction limit. The caller must check for other unconfirmed relatives.

### Results

`Bump::fee` and `Bump::weight` describe only the new transaction.
`Bump::added_inputs` counts the wallet coins that the selector adds to the required inputs.
Additional coins must be confirmed and unfrozen. Each must exceed the fee for a
standalone key-path input. Replacements use the highest of the target, incremental
relay and required replacement rates. The fixed eviction fees apply only once.
A child uses the higher of its relay minimum and the package target. If the parent
and the minimum child fee still cover the package target after adding the input,
only the relay minimum applies. The required parent coin and original inputs do
not need a positive effective value.

For a replacement, `Bump::rate` describes the final transaction alone. For a child,
the rate covers the parent and child together. `EffectiveRate` preserves the total fee and
virtual size. Its `sat_per_kvb` field rounds down for display. The estimate limit applies
to requested rates. The actual rate can exceed that limit.

- `flags.dropped_change` indicates a positive `extra_fee`. This field measures the
  replacement fee above the minimum for its final size when change cannot reach dust.
- `flags.high_fee` warns when the new fee exceeds 10% of the amount paid.
  The comparison uses the original recipients for a replacement and the wallet return for a child.

`BumpError::NoCoins` reports a replacement shortfall. `BumpError::OutputTooSmall`
reports a child shortfall, including the minimum output. Both report the
smallest gap across standard input counts. The wider count at input 253 can
increase the gap. Later coins can offset that cost. An oversized top-up only
explains the failure if it covers the fee at its actual size.
`BumpError::TooManyEvictions` gives the count including the original payment.
`BumpError::Selection` preserves the selector's errors, including frozen picks,
repeated outpoints, amount limits and overweight transactions.

## Tests

Run `cargo test --offline --locked -p ofw-select` from `wallet/`. Tests compare small
searches with exhaustive subset enumeration and exercise the search limit on 40,000 coins.
