# Security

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

Tell me what you found, how to reproduce it and which version and system you used. I'll answer as soon as I
can, and I'll credit you in the release notes unless you'd rather I didn't.
