# Security

OpenFROST's signers hold shares of Bitcoin wallets, so a security problem in them can cost people
money. Please report a problem privately first, so that the maintainers can fix the problem before
it is public.

## Reporting

Report a vulnerability through GitHub's private vulnerability reporting. Open the repository's
**Security** tab and choose **Report a vulnerability**, or go straight to
[the report form](https://github.com/Open-FROST/openfrost/security/advisories/new). Only the
maintainers see the report. Say which signer and which version you used, what an attacker could
do, and how to reproduce the problem.

A low-risk problem can go in a [public issue](https://github.com/Open-FROST/openfrost/issues). A
problem is low-risk when nobody can use it to steal funds or lock out a user. It must also give no
way to learn a share or a device password, or to make a signer act without its user's
confirmation. If you aren't sure, report
the problem privately.

## Scope

- **Signers.** The reference signers are Android and iPhone apps on the shared `signer-core`, with
  hardware protection, and they talk to their wallet app only by QR. The scope covers the shared
  core and each phone app as it lands. The parked `signer-laptop` and the development
  `signer-desktop` aren't for real funds, but a report about them can still expose a flaw in the
  shared core.
- **signer-core.** The scope covers the protocol session, the flows, the sealed state directory
  and the device PRF.

OpenFROST's pinned fork of `frostsnap_core`, `frostsnap_comms`, `frost_backup` and
`frostsnap_coordinator` is in scope. Fixes, such as secret wipes in memory, go openly into that
fork after coordinated disclosure. Frostsnap's app, firmware and upstream crates follow
[Frostsnap's security policy](https://github.com/frostsnap/frostsnap/blob/master/SECURITY.md). If
a vulnerability affects both projects, report the problem to each project.

The [phone design](doc/design/phone-signer.md#secrets-in-memory) describes the planned protections
and their limits. StrongBox and iPhone get Strong assurance, and TrustZone-only Android gets
Standard. These levels describe hardware protection at rest. They don't protect a share from a
compromised OS.

The limitations in [the roadmap](doc/roadmap.md#limitations) and its
[Parked section](doc/roadmap.md#parked) are already known. The main limitation is that a signer
started from restored or copied state can reuse a nonce. The fix belongs in the pinned fork, as
[frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694) tracks. A new way to trigger a
known limitation is still worth a report.
