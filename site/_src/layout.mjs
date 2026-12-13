const REPO = 'https://github.com/tonieninja/zenith-player';
const ORIGIN = 'https://zenithplayer.me';

/** Języki strony i ich adresy; kolejność jak w menu aplikacji. */
export const LANGS = {
  en: '/',
  pl: '/pl/',
  de: '/de/',
  es: '/es/',
  fr: '/fr/',
  'pt-BR': '/pt-br/',
  it: '/it/',
};

export const html = (strings, ...values) =>
  String.raw(
    { raw: strings },
    ...values.map((v) => (Array.isArray(v) ? v.join('') : v === false ? '' : (v ?? '')))
  );

/** Kolejne `<a>` z tekstu dostają kolejne adresy, więc tłumacz nie widzi linków. */
export function links(text, ...attrs) {
  const out = text.replace(/<a>/g, () => `<a ${attrs.shift()}>`);
  if (attrs.length || out.includes('<a undefined>')) throw new Error(`liczba linków: ${text}`);
  return out;
}

export const repo = (path = '') => `href="${REPO}${path}"`;
export const english = (lang) => (lang === 'en' ? '' : ' hreflang="en"');
export const day = (lang, date) =>
  new Intl.DateTimeFormat(lang === 'en' ? 'en-GB' : lang, {
    dateStyle: 'long',
    timeZone: 'UTC',
  }).format(new Date(date));

/** Rozmiar zapisany po swojemu w każdym języku: 11.7 MB, 11,7 MB, 11,7 Mo. */
export const megabytes = (lang, n, digits = 0) =>
  new Intl.NumberFormat(lang, {
    style: 'unit',
    unit: 'megabyte',
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  }).format(n);

const FONTS = [
  'newsreader-normal-300_700',
  'newsreader-italic-300_700',
  'ibm-plex-mono-normal-400',
];

// system z UA ustalony przed pierwszym malowaniem, żeby przycisk pobierania nie przeskakiwał
const OS_SCRIPT = `(() => {
        const ua = navigator.userAgent;
        // iPadOS przedstawia się jako Macintosh, zdradza go dopiero ekran dotykowy
        const phone =
          /Android|iPhone|iPad/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1);
        const arm = /aarch64|arm64/i.test(ua + navigator.platform);
        const os = phone
          ? 'phone'
          : /Mac OS X|Macintosh/.test(ua)
            ? 'mac'
            : /Linux|X11|CrOS/.test(ua)
              ? arm
                ? 'linux-arm'
                : 'linux'
              : /Windows/.test(ua)
                ? /Win64|WOW64|x64/.test(ua)
                  ? 'windows-x64'
                  : 'windows-x86'
                : '';
        if (os) document.documentElement.dataset.os = os;
      })();`;

/**
 * Wspólna rama strony. `page` to ścieżka pod katalogiem języka, a `langs` języki, w których ta strona istnieje.
 */
export function layout({ t, lang, page = '', langs, title, description, schema, os, body }) {
  const all = langs ?? Object.keys(LANGS);
  const url = (l) => `${ORIGIN}${LANGS[l]}${page}`;
  const home = LANGS[lang];
  // strony tylko po angielsku odsyłają z listy języków na stronę główną w tym języku
  const other = (l) => LANGS[l] + (all.includes(l) ? page : '');
  const fonts = FONTS.map((f) => `${f}-latin`);
  if (lang === 'pl') fonts.push(...FONTS.slice(0, 2).map((f) => `${f}-latin-ext`));
  const alternates = all.length > 1 ? [...all, 'x-default'] : [];

  return html`<!doctype html>
    <html lang="${lang}">
      <head>
        <meta charset="utf-8" />
        <meta name="viewport" content="width=device-width, initial-scale=1" />
        <title>${title}</title>
        <meta name="description" content="${description}" />
        <meta name="theme-color" content="#f7f5ef" media="(prefers-color-scheme: light)" />
        <meta name="theme-color" content="#0b0c0f" />
        <meta
          name="google-site-verification"
          content="5AWFCaBZgKb8H4aiF2zcZ9exa351zLVVjMM5OSNMlU8"
        />
        <link rel="icon" href="/img/icon.png" />
        <link rel="canonical" href="${url(lang)}" />
        ${alternates.map(
          (l) =>
            `<link rel="alternate" hreflang="${l}" href="${url(l === 'x-default' ? 'en' : l)}" />\n`
        )}
        <meta property="og:type" content="website" />
        <meta property="og:site_name" content="Zenith Player" />
        <meta property="og:locale" content="${t.locale}" />
        <meta property="og:title" content="${title}" />
        <meta property="og:description" content="${page ? description : t.ogDescription}" />
        <meta property="og:url" content="${url(lang)}" />
        <meta property="og:image" content="${ORIGIN}/img/social.png" />
        <meta name="twitter:card" content="summary_large_image" />
        ${schema && `<script type="application/ld+json">${JSON.stringify(schema)}</script>`}
        ${
          os &&
          `<script>
      ${OS_SCRIPT}
    </script>`
        }
        ${fonts.map(
          (f) =>
            `<link rel="preload" href="/fonts/${f}.woff2" as="font" type="font/woff2" crossorigin />\n`
        )}
        <link rel="stylesheet" href="/fonts/fonts.css" />
        <link rel="stylesheet" href="/style.css" />
      </head>
      <body>
        <a class="skip" href="${home}#download">${t.skip}</a>
        <div class="sheet">
          <header class="top">
            <a class="mark" href="${home}"
              ><img src="/img/icon.png" alt="" width="28" height="28" />Zenith Player</a
            >
            <nav aria-label="${t.nav}">
              <a class="hide-s" href="${home}#tracks">${t.navTracks}</a>
              <a href="${home}#download">${t.navDownload}</a>
              <a class="hide-s" href="${home}compare/">${t.navCompare}</a>
              <a class="hide-s" href="/help/" ${english(lang)}>${t.navHelp}</a>
              <a class="hide-m" ${repo()}>GitHub</a>
              <details class="langs">
                <summary aria-label="${t.language}: ${t.name}">
                  ${lang.slice(0, 2).toUpperCase()}
                </summary>
                <ul>
                  ${Object.entries(t.names).map(
                    ([l, name]) =>
                      `<li><a href="${other(l)}" hreflang="${l}" lang="${l}"${l === lang ? ' aria-current="true"' : ''}>${name}</a></li>`
                  )}
                </ul>
              </details>
            </nav>
          </header>

          <main>${body}</main>

          <footer class="back">
            <div class="cat">ZENITH <span data-version></span><br />AGPL-3.0</div>
            <div>
              <p>
                <a ${repo()}>GitHub</a> · <a ${repo('/releases')}>${t.footReleases}</a> ·
                <a href="${home}compare/">${t.navCompare}</a> ·
                <a href="/help/" ${english(lang)}>${t.navHelp}</a> ·
                <a ${repo('/discussions')}>${t.footDiscussions}</a> ·
                <a href="https://discord.gg/b5raDnbFQY">Discord</a> ·
                <a href="/privacy/" ${english(lang)}>${t.footPrivacy}</a> ·
                <a href="https://buymeacoffee.com/tonieninja">${t.footCoffee}</a>
              </p>
              <p>${t.disclaimer}</p>
              ${lang !== 'en' && `<p lang="en">${t.disclaimerEn}</p>`}
            </div>
          </footer>
        </div>
        <script src="/main.js" defer></script>
      </body>
    </html>`;
}

export { ORIGIN, REPO };
