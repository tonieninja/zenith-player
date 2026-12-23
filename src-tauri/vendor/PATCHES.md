# Changes against crates.io

`[patch.crates-io]` in `app/Cargo.toml` swaps wry for the copy here. The weekly `dependencies`
workflow (`scripts/dependencies.mjs audit`) warns when crates.io has a newer release in the same line; then copy the
new release over the folder, apply the changes below again, and check whether any of them landed upstream.

Checked against wry 0.58.2 on 18 December 2026: none of them is upstream. wry only opens the Google sign-in window.

## wry 0.58.2

- `src/webkitgtk/mod.rs`, `src/webkitgtk/synthetic_mouse_events.rs`: `evaluate_javascript` instead of
  `run_javascript`, which WebKitGTK deprecated; the result comes back as a JS value without the extra wrapper.
  `Cargo.toml` asks for WebKitGTK 2.40, which has that function.
- `src/webkitgtk/web_context.rs`: `ZENITH_WEBKIT_MP="limit_mb:conservative:strict:poll_s"` sets WebKitGTK memory
  pressure settings when the web context is built. Used to measure RAM on Linux.
- `examples/custom_protocol/wasm.wasm` removed: OpenSSF Scorecard flags binaries in the repository.
