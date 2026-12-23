# ofw-script-policy

This crate answers which Bitcoin payment scripts OpenFROST accepts. The list is closed.
A new form needs an explicit rule and tests. There is no override or activation setting.
The crate uses `no_std`, has no dependencies and walks borrowed bytes without allocation
or recursion. [Decision 59](../decisions.md#59-pay-only-to-recognized-scripts) explains
why the wallet, Nostr and signers need one policy. The wallet checks BIP-21 requests
today. The [roadmap](../roadmap.md#wallet) lists the remaining callers.

## API and limits

Each check takes a byte slice and returns the recognized form or a `Refusal`.
`Refusal::text()` gives the message to show.

- `check_output(script_pubkey)` returns an `OutputForm`. The wallet's `check_payable`
  does not yet refuse a Taproot output whose 32 bytes fail to encode a valid x-only key.
- `check_redeem_script(script)` and `check_witness_script(script)` return a `ScriptForm`.
  Only the first can return a witness program.
- `check_tapleaf(leaf_version, script)` returns a `LeafForm`. The caller clears the low
  bit of the control byte before passing the version. The caller must also validate
  each 32-byte key in the leaf as an x-only secp256k1 public key.

A P2SH or P2WSH output alone hides its script. A P2TR output hides whether it has a
script tree and what any leaves contain. Approval of the outer form says nothing
about those hidden conditions. For a disclosed script, the caller must first verify
its HASH160, SHA-256 or Taproot commitment against the output. Then check the script
in the right context. The crate checks byte patterns only. It does no hashing, key
validation, script execution or ownership checks.
The policy refuses repeated keys in multisig and tapleaf templates as `Unsupported`,
comparing all pushed bytes including the `02` or `03` prefix in multisig.

## Output scripts

Hex bytes must match the whole script. `<n>` stands for exactly `n` bytes of data.
A [BIP 141](https://bips.dev/141/#witness-program) witness program starts with `00`
or `51` through `60`, then a direct push of 2 to 40 bytes. The push must end at the
end of the script. [BIP 341](https://bips.dev/341/#script-validation-rules) applies
Taproot rules only to native v1 programs of 32 bytes.

| Script | Result |
| --- | --- |
| `76 a9 14 <20> 88 ac` | `P2pkh` |
| `a9 14 <20> 87` | `P2sh` |
| `00 14 <20>` | `V0KeyHash` |
| `00 20 <32>` | `V0ScriptHash` |
| `51 20 <32>` | `V1Taproot` |
| `52 20 <32>` | `NotActiveYet` |
| All other v1 through v16 programs, including the anchor `51 02 4e 73` | `NoSpendingRules` |
| Other v0 lengths and every other script | `Unsupported` |

The last row includes `52 4c 20 <32>`, P2PK, bare multisig, `OP_TRUE` and `OP_RETURN`.
The amount makes no difference, even when it is zero.

## Disclosed redeem and witness scripts

| Script | Result |
| --- | --- |
| P2SH redeem script `00 14 <20>` or `00 20 <32>` | `V0KeyHash` or `V0ScriptHash` |
| P2SH redeem script with another v0 program length | `Unsupported` |
| P2SH redeem script with a v1 through v16 program, including v1 or v2 at 32 bytes | `NoSpendingRules` |
| Redeem script or P2WSH witness script matching the multisig template | `Multisig { required, keys }` |
| Anything else, including a witness program used as a witness script | `Unsupported` |

Multisig is `OP_k`, then `n` direct pushes of 33 bytes starting with `02` or `03`,
then `OP_n CHECKMULTISIG`. The script has exactly `3 + 34n` bytes and `1 <= k <= n <= 15`.

## Disclosed tapleaves

| Version and script | Result |
| --- | --- |
| `0xc0` with a decoded `OP_SUCCESSx` | `NoSpendingRules` |
| `0xc0` matching a template below | `SingleKey`, `AllOf { keys }` or `Threshold { required, keys }` |
| `0xc0` with only unknown keys in a single-key or all-of template | `NoSpendingRules` |
| `0xc0` with at least `k` unknown keys in a threshold template | `NoSpendingRules` |
| `0xc0` with other mixtures of known and unknown key sizes | `Unsupported` |
| Any other `0xc0` script, including a time lock or hash lock | `Unsupported` |
| `0xc2` with any script | `NotActiveYet` |
| Every other version | `NoSpendingRules` |

Each accepted key is `20 <32>`. A direct push of 1 to 75 bytes other than 32
in a key position is an unknown key. Any nonempty signature counts for that key.
Each template consumes the entire script.

- A single key takes `CHECKSIG`.
- To require all `n` signatures, use 2 to 20 keys. Each key except the last takes
  `CHECKSIGVERIFY`. The last takes `CHECKSIG`.
- To require exactly `k` signatures from `n` keys, use 2 to 20 keys. The first key
  takes `CHECKSIG` and each later key takes `CHECKSIGADD`. The script ends in
  `k NUMEQUAL`, with `1 <= k <= n`.
  Encode 1 through 16 as `OP_1` through `OP_16` and 17 through 20 as a one-byte push.

For `0xc0`, [BIP 342](https://bips.dev/342/#specification) makes decoding order matter.
The check looks for `OP_SUCCESSx` before matching templates. It skips pushed bytes,
sees opcodes even in unexecuted branches and stops at a truncated push. An earlier
`OP_SUCCESSx` still takes precedence. A future activation for v2 must leave `0xc2`
refused under v1.
