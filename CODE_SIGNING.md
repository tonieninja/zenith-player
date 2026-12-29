# ![Code signing policy](assets/docs/signing.webp)

Zenith's builds aren't signed yet. This is the policy they will follow once the project is accepted for free
code signing provided by [SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org).

## What will be signed

Only the Windows files built from this repository: `zenith-player.exe` (installed and portable), the
NSIS setup and the MSI. They're built by GitHub Actions ([build.yml](.github/workflows/build.yml)) from a
`v*` tag, uploaded to SignPath straight from the workflow run and signed only after a manual approval.
Nothing built on a personal machine and no third-party binaries will be signed with this certificate.

Releases from before that day stay unsigned.

## Team roles

- Committers and reviewers: [tonieninja](https://github.com/tonieninja)
- Approvers: [tonieninja](https://github.com/tonieninja)

All of them use multi-factor authentication on GitHub and SignPath.

## Privacy policy

To play music Zenith connects to YouTube Music, to the lyrics sources you leave on and to GitHub for updates. After a
crash it sends a report, and once per version it counts the install; one switch, on the first screen and in Settings,
turns both off. It sends nothing else unless you ask for it. The full list is in [PRIVACY.md](PRIVACY.md).

## Changes to the system

The setup exe installs for the current Windows account, the MSI for all users. A Windows Firewall rule
for the phone remote is added only after you agree: the setup exe asks on its last page, the phone remote has a button in
Settings, and Windows asks for administrator permission first. The setup exe's
uninstaller removes the rule; after the MSI or the portable exe, remove it in Windows Firewall.
