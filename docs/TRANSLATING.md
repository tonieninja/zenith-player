# ![Translating Zenith](../assets/docs/translating.webp)

The interface text lives in `src/i18n/locales/<code>.json`, one flat JSON file per language. `en.json` is the
source: every other file uses the same keys. While you work, a key missing from a translation shows the
English text.

Placeholders like `{count}` or `{name}` must stay in the translation exactly as written. The test
`pnpm test repo` fails when one goes missing or when a file has a key that `en.json` doesn't.

The browser extension has four short texts of its own in `extension/_locales/<code>/messages.json`, with an
underscore in the code (`pt_BR`).

The translations are kept only in this repository, so there's no Weblate and no pull requests for them. If a word in your language is
wrong or sounds odd, [open an issue](https://github.com/tonieninja/zenith-player/issues/new/choose) with the text as you
see it and how you would say it.

## How the texts are written

- The names of buttons, pages and settings are the same everywhere: in a hint, in an error, on the website and in the
  docs. When YouTube Music has a word for something in that language, Zenith uses it.
- Every language keeps one form of address through the whole program.

## Adding a language in the code

1. Copy `en.json` to `<code>.json` (`de`, `pt-BR`, ...) and translate the values.
2. Add the code with its own name (`Deutsch`, not `German`) to `FILES` in `src-tauri/src/i18n.rs`. The files are built
   into the program there. Add it also to `Lang::of` in `src-tauri/src/lyrics/mod.rs` with `hl` for YouTube Music (the
   language of shelf titles) and `gl`, the country used when the system doesn't tell one.
3. Translate the four texts of the browser extension, and the website: `site/_src/text/<code>.json` with the code added
   to `LANGS` in `site/_src/layout.mjs`.

[All documents](README.md)
