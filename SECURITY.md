# Security

OpenFROST's signers hold shares of Bitcoin wallets, so a security problem in them can cost people
money. Please report one privately first, so it can be fixed before it is public.

## Reporting

Report a vulnerability through GitHub's private vulnerability reporting. Open the repository's
**Security** tab and choose **Report a vulnerability**, or go straight to
[the report form](https://github.com/Open-FROST/openfrost/security/advisories/new). Only the
maintainers see the report. Say which signer and which version you used, what an attacker could
do, and how to reproduce the problem.

A low-risk problem can go in a [public issue](https://github.com/Open-FROST/openfrost/issues). A
problem is low-risk when nobody can use it to steal funds, lock a user out, learn a share or a
device password, or make a signer act without its user's confirmation. If you aren't sure, report
it privately.

## Scope

- **The signers.** The reference direction is Android and iPhone apps sharing `signer-core`,
  with hardware protection and QR-only wallet exchange. The phone apps are planned. The scope
  includes their shared core and any phone implementation as it lands. The retained `signer-pi`
  and `signer-laptop` are parked, with no further work planned and no recommendation for real
  funds. `signer-desktop` remains for development only. Reports about retained code can still
  expose flaws in the shared core.
- **signer-core.** The scope covers the protocol session, the flows, the sealed state directory and
  the device PRF.
- **The Pi setup files.** The scope covers everything in `pi/`, which turns Raspberry Pi OS into a
  signer, and `scripts/build-pi.sh`.

OpenFROST's pinned fork of `frostsnap_core`, `frostsnap_comms`, `frost_backup` and
`frostsnap_coordinator` is in scope. Fixes, including secret wiping, go openly into that fork
after coordinated disclosure. OpenFROST no longer plans upstream changes to Frostsnap.
Frostsnap's app, firmware and upstream crates follow
[Frostsnap's security policy](https://github.com/frostsnap/frostsnap/blob/master/SECURITY.md).
If a vulnerability affects both projects, report the problem to each project.

The [phone design](doc/design/phone-signer.md#secrets-in-memory) describes the proposed protections
and limits. StrongBox and iPhone receive Strong assurance, and TrustZone-only Android receives
Standard. These levels describe hardware protection at rest, not immunity to a compromised OS.
Every component touching key material needs a reviewed Secrets in memory design before code.

The limitations in [the roadmap](doc/roadmap.md#limitations) and its
[Parked section](doc/roadmap.md#parked) are known already. The main one is
that a signer started from restored or copied state can reuse a nonce until
the problem tracked by [frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694) is fixed
in the pinned fork. A new way to trigger a known limitation is still worth a report.
