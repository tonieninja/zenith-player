# Contributing

PRs are welcome. Setup is in [docs/BUILDING.md](../docs/BUILDING.md): `pnpm install`, then `pnpm tauri dev`.

Before sending one, run `pnpm test`, `pnpm typecheck`, `pnpm lint` and `cargo test` in `src-tauri`.

- Keep the UI in English and Polish, both strings live in `src/i18n/index.ts`.
- Don't add YouTube or Google logos or call the app official.
- The UI will move to a native toolkit, picked after prototypes. New logic that can live in Rust (`src-tauri/src`) will survive that,
  so prefer it there. Settings that need to outlive the port go to `prefs.rs` or SQLite, not `localStorage`.
- There's one dark look on purpose. Please don't send themes, they'd have to be rebuilt after the port.

For a bigger change open an issue or a discussion first, so we can agree on it before you spend the time.

Releases: [docs/RELEASING.md](../docs/RELEASING.md).
