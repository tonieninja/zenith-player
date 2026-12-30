# ![Security](../assets/docs/security.webp)

Don't open a public issue. Use "Report a vulnerability" on the
[Security tab](https://github.com/tonieninja/zenith-player/security), it's private. Include the version, your system and how to reproduce it.
I'll answer as soon as I can and credit you in the release notes, unless you don't want that.

Only the latest release gets fixes.

## Scope

- the Google session, i.e. the cookies Zenith keeps after sign-in
- the phone remote: a server on your local network, with pairing, and the encrypted relay used over the
  internet and by Play Anywhere
- the local API and MCP server on 127.0.0.1 and its token
- the sandbox for your own plugins
- the karaoke download (model and ONNX Runtime, checked against fixed SHA-256 sums)
- the updater and the release files
- the local proxy that streams audio and covers to the window

## Threat model

| Someone with                     | could try to                                             | and this stops them                                                                                               |
| -------------------------------- | -------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| a web page or a `zenith://` link | control the player                                       | a link can only add a song to the queue; the local servers check the host and need a token                        |
| a file or a playlist you open    | crash Zenith or make your computer call a device at home | size limits, cleaned file names, covers only over https from public addresses                                     |
| a plugin                         | read files or cookies, send something out                | it runs in a separate process with no files and no network, and if the system can't set that up, it doesn't start |
| your network or the relay        | read what you play, guess the PIN                        | the PIN and the key never travel, and the relay only sees encrypted messages                                      |
| the update server                | hand out a changed or an old build                       | updates are signed together with their version, and the public key is built into the app                          |

Keys, cookies, tokens, e-mails and folder names are cut from crash reports and settings backups before they're written. The session file
is encrypted with the system key store. Malware that already runs on your account is out of scope.

The update signing key has two offline copies. What happens if it leaks or gets lost:
[RELEASING.md](../docs/RELEASING.md#the-update-signing-key).
