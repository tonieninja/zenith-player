# Translating Zenith

The interface text lives in `src/i18n/locales/<code>.json`, one flat JSON file per language. `en.json` is the
source: every other file uses the same keys. A key missing from a translation shows the English text, so a
language can ship half done.

Placeholders like `{count}` or `{name}` must stay in the translation exactly as written. The test
`pnpm test core` fails when one goes missing or when a file has a key that `en.json` doesn't.

The browser extension has four short texts of its own in `extension/_locales/<code>/messages.json`, with an
underscore in the code (`pt_BR`). A language missing there shows the English text.

## Adding a language

1. Copy `en.json` to `<code>.json` (`de`, `pt-BR`, ...) and translate the values.
2. Add the language to `LANGUAGES` in `src/i18n/index.ts` with its own name (`Deutsch`, not `German`), the locale
   used for dates and `hl`, and to `Lang::of` in `src-tauri/src/lyrics/mod.rs` with `hl` for YouTube Music (the
   language of shelf titles) and `gl`, the country used when the system doesn't tell one.
3. Import the file next to the other languages in the same file and add it to `translations`.
4. Optional: the mini player and the lyrics overlay have 16 short texts in `AUX_STRINGS` in
   `src/utils/auxWindow.ts`, and plugin names and descriptions are the `pluginName_<id>` and `pluginDesc_<id>` keys
   in `en.json`. Without them those places stay in English.

## Weblate

The files work as a Weblate component with these settings:

- File format: JSON file
- File mask: `src/i18n/locales/*.json`
- Monolingual base language file: `src/i18n/locales/en.json`
- Template for new translations: `src/i18n/locales/en.json`

A new language from Weblate still needs steps 2 and 3 above before it shows up in Settings.
