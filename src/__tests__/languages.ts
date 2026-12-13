import { translations, type Language, type Strings } from '../i18n';

const files = import.meta.glob<Strings>('../i18n/locales/*.json', {
  eager: true,
  import: 'default',
});

// w aplikacji teksty poza angielskimi oddaje Rust
for (const [path, texts] of Object.entries(files))
  translations[/([\w-]+)\.json$/.exec(path)![1] as Language] = texts;
