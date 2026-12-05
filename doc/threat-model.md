# Threat model

FROST splits one Bitcoin key across *n* signers, so that any *t* of them can sign. This page says what FROST protects you from and what it leaves open. It also says why the manufacturers of your signers matter as much as their number.

## Summary

- Fewer than *t* bad signers can't steal, even with help from a bad wallet app.
- *t* or more bad signers can steal the whole wallet.
- A signer is only as trustworthy as its manufacturer's firmware. If one manufacturer's firmware runs on *t* of your signers, one bad release from that manufacturer can take everything at once. The cause could be a stolen signing key, an insider, a compromised supply chain or a serious bug. More signers from the same manufacturer don't help.

So **no single manufacturer should run on *t* or more of your signers.**

## Independence

A threshold protects you when signers fail independently. Signers from one manufacturer don't fail independently, because they share the same firmware, the same update signing key and the same supply chain. One problem reaches all of them at the same moment.

Today, every signer that works with a Frostsnap wallet is a Frostsnap device, so every Frostsnap wallet has a single manufacturer. An attacker who compromised that manufacturer would reach every wallet's whole stack at once. This isn't about Frostsnap in particular. The same applies to every manufacturer, including OpenFROST. OpenFROST exists so that no wallet has to depend on one manufacturer.

OpenFROST's reference signers are Android and iPhone apps on one shared Rust core. A compromised release of that app could reach every phone that runs the release, even across phone brands. StrongBox, TrustZone and the Secure Enclave protect stored keys, but they don't remove the shared software risk.

The [phone design](design/phone-signer.md) gives Strong assurance to StrongBox and iPhone, and Standard assurance to TrustZone-only Android. These levels describe hardware protection at rest. An exploited OS can read an unsealed share in memory.

Use Strong phones where you can, and keep at most one Standard phone in a wallet. A skilled attacker with a lab has a realistic chance against TrustZone, and attackers exploited TEE software bugs on real phones. The signer warns at setup on a Standard phone, and OpenFROST Wallet warns at keygen when two or more signers are Standard. A threshold still needs independent shares.

## Mixing

| Wallet | Theft | Lockout | Mix |
|---|---|---|---|
| 2-of-3 | 2 bad signers | 2 bad signers | Three manufacturers, one signer each |
| 3-of-5 | 3 bad signers | 3 bad signers | No manufacturer on more than two of the five signers |

- **Theft.** Keep every manufacturer on fewer than *t* of your signers.
- **Lockout.** A manufacturer on *n − t + 1* or more of your signers can refuse to sign. It can lock your funds or hold them to ransom. Avoid that risk too, where your choice of signers gives you room.
- **Software.** A software signer counts as a manufacturer. Several phones with the same signer app count as one software manufacturer.

## Attackers

| Attacker | Theft | Attacks | Defence |
|---|---|---|---|
| Bad firmware on fewer than *t* signers | No | It can leak its own share, refuse to sign, show a backup that doesn't work, or confirm a false address. | The threshold protects you, with signers from other manufacturers. |
| Bad firmware on *t* or more signers | **Yes, everything** | It can sign any transaction. | Keep every manufacturer on fewer than *t* signers. |
| Bad firmware on *n − t + 1* or more signers | Only if those signers are also *t* or more, as in a 2-of-3 wallet | It can lock your funds. | Keep every manufacturer on fewer than *n − t + 1* signers. |
| A bad wallet app, with honest signers | Not without fooling you | It can show a false receive address or ask you to sign a payment you didn't mean. It can see your addresses and balances, and try to set up a wallet that it controls. | Check addresses and payments on the signers' screens, and compare the keygen check on every signer. |
| A bad wallet app with bad firmware on fewer than *t* signers | Not without fooling you | It can do everything in the row above, and the bad signers "confirm" what the wallet app shows. They can also hand the wallet app their own shares, which are still fewer than *t*. | Check on a signer from a different manufacturer. |

## Users

1. **Mix manufacturers.** Keep every manufacturer on fewer than *t* of your signers.
2. **Compare the keygen check.** Compare it on every signer when you create a wallet. The check stops a bad wallet app from setting up a wallet that the app controls.
3. **Check addresses.** Check a receive address on a signer before you share the address. For large amounts, check it on signers from two different manufacturers. A bad wallet app and a bad signer from the same manufacturer can agree on a false address. A signer from another manufacturer shows the real address.
4. **Read every payment on the signer before you confirm.** An honest signer shows the real outputs and fee, whatever the wallet app shows.
5. **Keep your backups.** A bad signer could show you a backup that doesn't restore. Backups from other manufacturers' signers still restore.
6. **Keep your signers physically safe.** An attacker could copy a signer's storage and later put the old copy back. With control of your wallet app too, the attacker could make that signer use a nonce twice. That leaks its share, though it's still only one share.

## Manufacturers

The [Signer Protocol](protocol.md) sets these requirements. [manufacturers.md](manufacturers.md) explains each requirement.

- **Show and confirm on the signer.** Keygen checks, payments, backups and erases show on the signer, and the user confirms them there, never on the wallet app alone.
- **Never use a nonce twice.** Save nonce state before any signature share leaves the signer, and never go back to an earlier nonce ([frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694)).
- **Stay safe against a bad wallet app.** A signer never relies on the wallet app for its own safety.

OpenFROST also recommends these practices to every manufacturer.

- Sign firmware updates, and have the user confirm each update on the signer.
- Publish the source and make builds reproducible, so anyone can check that the firmware matches the source.

## Apps

OpenFROST asks these things of every wallet app that coordinates signers.

- **Randomize every signing session.** The wallet app adds its own randomness to every signature. A bad signer then can't leak its share through its signatures on the blockchain, which is the [Dark Skippy](https://darkskippy.com/) attack. The Signer Protocol requires this step.
- **Make a check one tap.** A check of an address on a signer should take one tap, and the wallet app should suggest a check on a second manufacturer.
- **Show each signer's manufacturer.** Users can then see which manufacturers hold their shares.

## Limits

- **Shared code.** Signers built on the same open-source FROST code share its bugs. A mix of manufacturers protects you from one manufacturer's keys, people and supply chain, but not from a bug in the common code. Anyone can review that code, which is open and small. Independent implementations of the same protocol would reduce this risk further.
- **Your computer.** The wallet app can see your wallet's addresses and balances. A compromised computer can track your coins, but it can't spend your coins.
- **Physical attacks on a chip.** Someone who has your signer and lab equipment might extract its share from the chip. This model doesn't stop that extraction. But one share isn't enough to spend, because they would need *t* shares.
