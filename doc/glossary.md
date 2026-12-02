# Glossary

Each term here has one meaning, and the other docs use it only in that meaning.

**App.** The app is the Frostsnap app on a phone or computer. In FROST terms it is the
coordinator. It runs keygen with the signers, builds transactions, collects each signer's
signature shares and combines them into one signature. It holds no share, so it can't sign alone.

**Backup words.** A share's backup words are its share number and 25 words from the BIP39 word
list, written as `#2` followed by the words. They hold the share itself and two checksums. Backup
words restore one share onto a new signer. A wallet needs *t* of its shares' backups to be
restored in full.

**Device id.** A signer's device id is the public key of its long-term keypair, 33 bytes long.
Keygen encrypts the signer's share to this key. Erasing a signer gives the signer that replaces it
a new device id.

**Device password.** The device password unlocks a signer's state directory on that one device.
It encrypts the shares at rest, and the signer asks for it every time it starts. It isn't part of
any backup and changes no keys. That makes it different from a BIP39 passphrase, the "25th word"
that changes every key a seed makes. If you forget the device password, erase the signer and
restore its shares from their backup words.

**Keygen.** Keygen is the step that creates a wallet's key. The app and the signers each add
randomness, and each signer ends up with one share. No device ever holds the whole key.

**Keygen check.** The keygen check is a short code, such as `abcd ef01`, that the app and every
signer show at the end of keygen. The code comes from the keygen session's hash. If it matches on
the app and on every signer, they all agreed on the same key. Comparing it stops a bad app from
setting up a wallet it controls.

**Manufacturer.** A signer's manufacturer is the company or project whose firmware or software runs
on the signer. A signer names its manufacturer in its announcement, in the field named `maker`, and
the app shows the manufacturer. Signers from one manufacturer share their firmware, update signing
key and supply chain, so the [threat model](threat-model.md) counts manufacturers as well as
signers.

**Nonce.** A nonce is the one-time secret a signer uses in a signature. A nonce used in two
different signatures gives away the share.

**Nonce stream.** A nonce stream is a numbered sequence of nonces that a signer makes ahead of
signing. The app keeps the public half of each nonce, and the signer keeps a seed and an index for
each stream in a nonce slot. A signer saves its slot to disk before a signature share leaves it,
and never goes back to an earlier index.

**Share.** A share is one signer's piece of the wallet's key. Any *t* shares can sign together,
and fewer than *t* shares can't sign at all.

**Signer.** A signer is a device or program that holds one share of a wallet. It shows its user
what it is about to do and acts only after the user confirms the action on the signer. Frostsnap
devices and OpenFROST's signers are signers.

**Signer Protocol.** The Signer Protocol is the set of messages and rules a signer uses to talk to
the app. [protocol.md](protocol.md) holds a copy of version 1.

**State directory.** A signer's state directory is the folder where it keeps everything it holds:
its device secret, its shares, its name and its nonce slots. Everything in it but the `header` is
encrypted under the device password. Never copy a state directory or restore an old one, because a
signer started from old state can be led to use a nonce twice.

**Threshold.** The threshold is how many of a wallet's signers must sign, written *t* of *n*. A
2-of-3 wallet has three signers, and any two of them can sign.
