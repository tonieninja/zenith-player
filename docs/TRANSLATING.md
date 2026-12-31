# ![Translating Zenith](../assets/docs/translating.webp)

Something wrong or odd in your language? [Open an issue](https://github.com/tonieninja/zenith-player/issues/new/choose) with the text
as you see it and how you'd say it, or fix it and send a pull request. One word is enough.

Pull requests are only for the files below. If you speak the language, say so in the description, a few of them were never read by
a native speaker. Your text goes out under the license of the repo, AGPL-3.0-only.

## Files

- `locales/<code>.json`: interface, one flat file per language. `en.json` is the source, the rest have the same keys. A missing
  key shows the English text
- `extension/_locales/<code>/messages.json`: four texts of the browser extension, underscore in the code (`pt_BR`)
- `site/_src/text/<code>.json`: website

Keep placeholders like `{count}` and `{name}` as they are. `pnpm test repo` fails when one is missing or when the keys don't match
`en.json`.

## Rules

- Buttons, pages and settings have the same name everywhere: hints, errors, website, docs
- If YouTube Music has a word for it in that language, use that word
- One form of address per language

## Adding a language

1. Copy `en.json` to `<code>.json` (`de`, `pt-BR`, ...) and translate the values.
2. Add the code with its own name (`Deutsch`, not `German`) to `FILES` in `src-tauri/src/i18n.rs`. The files are built
   into the program there. Add it also to `Lang::of` in `src-tauri/src/lyrics/mod.rs` with `hl` for YouTube Music (the
   language of shelf titles) and `gl`, the country used when the system doesn't tell one.
3. Translate the four texts of the browser extension, and the website: `site/_src/text/<code>.json` with the code added
   to `LANGS` in `site/_src/layout.mjs`.

[All docs](README.md)
