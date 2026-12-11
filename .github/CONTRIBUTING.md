# Contributing

PRs are welcome. Setup is in [docs/BUILDING.md](../docs/BUILDING.md): `pnpm install`, then `pnpm tauri dev`.

Before sending one, run what CI runs: `pnpm test`, `pnpm typecheck`, `pnpm lint`, `pnpm format:check`, and
`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` in `src-tauri`.

- New UI text goes into `src/i18n/locales/en.json` and `pl.json`; the other languages show English until they're
  translated ([docs/TRANSLATING.md](../docs/TRANSLATING.md)).
- Don't add YouTube or Google logos or call the app official.
- Logic that can live in Rust (`src-tauri/src`) goes there: it keeps working with the window closed to the tray,
  and it survives if the UI moves to a native toolkit later. Settings go through `prefs.rs` into the database.
- Themes are planned (see What's next in the README). If you want to make one, start a discussion first, so it
  fits the theme system when it lands.
- A plugin that doesn't need to be built in can be one of your own plugins ([docs/PLUGINS.md](../docs/PLUGINS.md)).

For a bigger change open an issue or a discussion first, so we can agree on it before you spend the time.

Releases: [docs/RELEASING.md](../docs/RELEASING.md). Everyone here follows the [code of conduct](CODE_OF_CONDUCT.md).
