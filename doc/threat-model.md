# Threat model

FROST splits one Bitcoin key across *n* signers, so that any *t* of them can sign. This page says what that protects you from, what it doesn't, and why the makers of your signers matter as much as how many signers you have.

## The short version

- Fewer than *t* bad signers can't steal, even with a bad app helping them.
- *t* or more bad signers can steal everything.
- A signer is only as trustworthy as its maker's firmware. If one maker's firmware runs on *t* of your signers, one bad release from that maker can take everything at once. The cause could be a stolen signing key, an insider, a compromised supply chain or a serious bug. Adding more signers from the same maker doesn't help.

So **no single maker should run on *t* or more of your signers.**

## Why one maker is one point of failure

A threshold protects you when signers fail independently. Signers from one maker don't fail independently, because they share the same firmware, the same update signing key and the same supply chain. One problem reaches all of them at the same moment.

Today, every signer that works with a Frostsnap wallet is a Frostsnap device, so every Frostsnap wallet has a single maker. If that maker were ever compromised, every wallet's whole stack would be exposed at once. This isn't about Frostsnap in particular. The same applies to every maker, including the OpenFROST reference signer. OpenFROST exists so that no wallet has to depend on one maker.

## Choosing your signers

| Wallet | Theft needs | Lock-out needs | Safe against any one bad maker when |
|---|---|---|---|
| 2-of-3 | 2 bad signers | 2 bad signers | all three signers come from different makers |
| 3-of-5 | 3 bad signers | 3 bad signers | no maker has more than two of the five |

- **Theft.** Keep every maker on fewer than *t* of your signers.
- **Lock-out.** A maker on *n − t + 1* or more of your signers can refuse to sign. It can lock your funds or hold them to ransom. Avoid that too, where you can.
- A software signer counts as a maker. On a computer you trust, it's one more independent maker in the mix.

## What each attacker can do

| Attacker | Can it steal? | What it can do | What protects you |
|---|---|---|---|
| Bad firmware on fewer than *t* signers | No | Leak its own share. Refuse to sign. Show a backup that doesn't work. Confirm a false address. | The threshold, and signers from other makers. |
| Bad firmware on *t* or more signers | **Yes, everything** | Sign anything. | Never letting one maker reach *t*. |
| Bad firmware on *n − t + 1* or more signers | No | Lock you out. | Never letting one maker reach *n − t + 1*. |
| A bad app, with honest signers | Not without fooling you | Show a false receive address. Ask you to sign a payment you didn't mean. See your addresses and balances. Try to set up a wallet it controls. | Checking addresses and payments on the signers' screens, and comparing the keygen check on every signer. |
| A bad app working with bad firmware on fewer than *t* signers | Not without fooling you | All of the above, and the bad signers "confirm" what the app shows. They can also hand the app their own shares, which are still fewer than *t*. | Checking on a signer from a different maker. |

## What you should do

1. **Mix makers.** Keep every maker on fewer than *t* of your signers.
2. **Compare the keygen check on every signer** when you create a wallet. It's what stops a bad app from setting up a wallet it controls.
3. **Check a receive address on a signer** before you share it. For large amounts, check it on signers from two different makers. A bad app and a bad signer from the same maker can agree on a false address; a signer from another maker won't.
4. **Read every payment on the signer before you confirm.** An honest signer shows the real outputs and fee, whatever the app shows.
5. **Keep your backups.** A bad signer could show you a backup that doesn't restore. Backups from other makers' signers still do.
6. **Keep your signers physically safe.** Someone who copies a signer's storage, later puts the old copy back, and also controls your app could make that signer use a nonce twice. That leaks its share, though it's still only one share.

## What makers must do

The [Signer Protocol](https://github.com/frostsnap/frostsnap/pull/696) sets these as requirements:

- **Show and confirm on the signer.** Keygen checks, payments, backups and erases are shown on the signer and confirmed there, never on the app alone.
- **Never use a nonce twice.** Save nonce state before any signature share leaves the signer, and never go back to an earlier nonce ([frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694)).
- **Stay safe whatever the app does.** A signer never relies on the app for its own safety.

And these are strongly recommended:

- Sign firmware updates, and have the user confirm each update on the signer.
- Publish the source and make builds reproducible, so anyone can check that the firmware matches it.

## What apps must do

- **Randomize every signing session.** The app adds its own randomness to every signature, so a bad signer can't leak its share through the signatures it puts on the blockchain (the [Dark Skippy](https://darkskippy.com/) attack). This is a requirement of the Signer Protocol.
- **Make checking easy.** It should take one tap to check an address on a signer, and the app should suggest checking on a second maker.
- **Show each signer's maker**, so users can see their mix at a glance.

## What this doesn't cover

- **Shared code.** Signers built on the same open-source FROST code share its bugs. Mixing makers protects you from one maker's keys, people and supply chain, but not from a bug in the common code. That code is open and small, and anyone can review it. Independent implementations of the same protocol would reduce this further.
- **Your computer.** The app can see your wallet's addresses and balances. A compromised computer can track your coins, but it can't spend them.
- **Lab attacks** that pull a share out of one signer's chip. That's still one share.
