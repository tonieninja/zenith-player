# ![Code signing policy](assets/docs/signing.webp)

Builds aren't signed yet. This is the policy for when the project gets a certificate.

## What will be signed

Windows files built from this repository: `zenith-player.exe` (installed and portable), the NSIS setup and the MSI. GitHub Actions
([build.yml](.github/workflows/build.yml)) builds them from a `v*` tag and sends them for signing from the same run. Every signature
needs manual approval. Nothing built on a personal machine and no third-party binaries.

Older releases stay unsigned.

## Team roles

- Committers and reviewers: [tonieninja](https://github.com/tonieninja)
- Approvers: [tonieninja](https://github.com/tonieninja)

Multi-factor authentication on GitHub is on for all of them.

## Privacy policy

Zenith connects to YouTube Music, the lyrics sources you leave on, and GitHub for updates. It sends a report after a crash and counts the
install once per version. Both are on by default, one switch on the first screen and in Settings turns them off. Nothing else is sent
unless you ask for it. Full list: [PRIVACY.md](PRIVACY.md).

## Changes to the system

- The setup exe installs for the current Windows account, the MSI for all users.
- A Windows Firewall rule for the phone remote is added only if you agree, on the last page of the setup exe or with a button in Settings.
  Windows asks for administrator permission first.
- The uninstaller of the setup exe removes the rule. After the MSI or the portable exe, remove it in Windows Firewall.
