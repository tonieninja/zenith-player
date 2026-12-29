# ![Security](../assets/docs/security.webp)

Please don't open a public issue for a security problem. Use **Report a vulnerability** on the
[Security tab](https://github.com/tonieninja/zenith-player/security) instead, it stays private between us.

Only the latest release gets fixes.

Things I care about most:

- the Google session: the cookies Zenith keeps after you sign in, and where they can leak
- the phone remote: a server on your local network, with pairing, and the encrypted relay used over the
  internet and by Play Anywhere
- the local API and MCP server on 127.0.0.1 and its token
- the sandbox for your own plugins
- the karaoke download: the model and ONNX Runtime are checked against fixed SHA-256 sums before they're used
- the updater and the release files
- the local proxy that streams audio and covers to the window

## What could go wrong

| Someone with                     | could try to                                             | and this stops them                                                                                               |
| -------------------------------- | -------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| a web page or a `zenith://` link | control the player                                       | a link can only add a song to the queue; the local servers check the host and need a token                        |
| a file or a playlist you open    | crash Zenith or make your computer call a device at home | size limits, cleaned file names, covers only over https from public addresses                                     |
| a plugin                         | read files or cookies, send something out                | it runs in a separate process with no files and no network, and if the system can't set that up, it doesn't start |
| your network or the relay        | read what you play, guess the PIN                        | the PIN and the key never travel, and the relay only sees encrypted messages                                      |
| the update server                | hand out a changed or an old build                       | updates are signed together with their version, and the public key is built into the app                          |

Crash reports and settings backups have keys, cookies, tokens, e-mails and folder names cut out before they're written, and
the session file is encrypted with the system key store. Malware that already runs on your account is out of scope.

The key that signs updates has two offline copies, and [RELEASING.md](../docs/RELEASING.md#the-update-signing-key) says
how it is replaced when it leaks or gets lost.

Tell me what you found, how to reproduce it and which version and system you used. I'll answer as soon as I
can, and I'll credit you in the release notes unless you'd rather I didn't.
