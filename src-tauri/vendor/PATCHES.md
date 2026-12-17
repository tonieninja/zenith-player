# Changes against crates.io

`[patch.crates-io]` in `src-tauri/Cargo.toml` swaps these two crates for the copies here. The weekly `dependencies`
workflow (`scripts/dependencies.mjs audit`) warns when crates.io has a newer release in the same line; then copy the
new release over the folder, apply the changes below again, and check whether any of them landed upstream.

Checked against wry 0.58.2 and tauri-plugin-http 2.10.0 on 18 December 2026: none of them is upstream.

## wry 0.58.2

- `src/webkitgtk/mod.rs`, `src/webkitgtk/synthetic_mouse_events.rs`: `evaluate_javascript` instead of
  `run_javascript`, which WebKitGTK deprecated; the result comes back as a JS value without the extra wrapper.
- `src/webkitgtk/web_context.rs`: `ZENITH_WEBKIT_MP="limit_mb:conservative:strict:poll_s"` sets WebKitGTK memory
  pressure settings when the web context is built. Used to measure RAM on Linux.
- `examples/custom_protocol/wasm.wasm` removed: OpenSSF Scorecard flags binaries in the repository.

## tauri-plugin-http 2.10.0

- `src/commands.rs`: requests with the same timeout and redirect limit, and no proxy, scope or certificate
  override, share one `reqwest::Client` (up to 8), so a fetch doesn't start over with DNS, TCP and TLS.
- `src/commands.rs`: response bodies go to the page in batches of up to 256 KiB instead of one IPC message per
  HTTP/2 frame (16 KiB or less), since each message passes through the window thread.

Both crates leave with the WebView in 5.0.0, except wry for the sign-in window, which keeps the WebKitGTK changes.
