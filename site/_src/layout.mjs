export const ORIGIN = 'https://zenithplayer.me';
/** Pełna nazwa: samych „Zenith” jest w wyszukiwarkach kilka, w tym inne programy do YouTube. */
export const NAME = 'Zenith Player';
export const REPO = 'https://github.com/tonieninja/zenith-player';
export const DISCORD = 'https://discord.gg/b5raDnbFQY';

/** Języki aplikacji i początki ich adresów, w kolejności z menu programu. */
export const LANGS = Object.fromEntries(
  'en pl de es fr pt-BR it vi ko hi ja zh-CN zh-TW ru uk tr id th ar nl cs hu ro sv el da nb fi'
    .split(' ')
    .map((l) => [l, l === 'en' ? '/' : `/${l.toLowerCase()}/`])
);

/** Poradniki: adres i nazwa do stopki; treść leży w guides/ADRES.JĘZYK.md. */
export const GUIDES = {
  about: { en: 'About Zenith Player' },
  'youtube-music-desktop-app': {
    en: 'YouTube Music on a computer',
    pl: 'YouTube Music na komputerze',
    de: 'YouTube Music am PC',
  },
  'youtube-music-windows': { en: 'YouTube Music on Windows' },
  'youtube-music-linux': { en: 'YouTube Music on Linux' },
  'youtube-music-mac': { en: 'YouTube Music on a Mac' },
  'lightweight-youtube-music-player': { en: 'Memory compared' },
  'pear-desktop-alternative': { en: 'Pear Desktop alternative' },
  'ytmdesktop-alternative': { en: 'YTMDesktop alternative' },
  'ytm-rs-alternative': { en: 'Zenith or Aeri (ytm-rs)' },
  'limusic-alternative': { en: 'Zenith or limusic' },
  'spotify-alternative': { en: 'Spotify alternative' },
  android: { en: 'Android and iPhone' },
  'youtube-music-karaoke': { en: 'Karaoke and lyrics' },
  'lossless-music-player': { en: 'FLAC and lossless' },
};

/** Kolejne `<a>` z tekstu dostają kolejne adresy, więc tłumacz nie widzi linków. */
export function links(text, ...hrefs) {
  const out = text.replace(/<a>/g, () => `<a href="${hrefs.shift()}">`);
  if (hrefs.length || out.includes('"undefined"')) throw new Error(`liczba linków: ${text}`);
  return out;
}

/** Dane dla wyszukiwarek; `<` w tekście nie może zamknąć skryptu. */
export const ld = (data) =>
  `<script type="application/ld+json">${JSON.stringify({ '@context': 'https://schema.org', ...data }).replace(/</g, '\\u003c')}</script>\n`;

export const plain = (html) => html.replace(/<[^>]+>/g, '').replaceAll('&nbsp;', ' ');

/** Pytania i odpowiedzi widoczne na stronie, w postaci danych; w JSON encje HTML byłyby zwykłym tekstem. */
export const faq = (pairs) => {
  const text = (html) =>
    plain(html.replace(/<\/(p|li)>/g, ' '))
      .replaceAll('&lt;', '<')
      .replaceAll('&gt;', '>')
      .replaceAll('&amp;', '&')
      .trim();
  return {
    '@type': 'FAQPage',
    mainEntity: pairs.map(([q, a]) => ({
      '@type': 'Question',
      name: text(q),
      acceptedAnswer: { '@type': 'Answer', text: text(a) },
    })),
  };
};

// arabski też z cyframi 0-9, tak jak w tekstach strony
const latin = (lang) => `${lang === 'en' ? 'en-GB' : lang}-u-ca-gregory-nu-latn`;
export const number = (lang, n) => n.toLocaleString(latin(lang));
export const day = (lang, date) =>
  new Intl.DateTimeFormat(latin(lang), { dateStyle: 'long', timeZone: 'UTC' }).format(
    new Date(date)
  );

/** Rozmiar zapisany po swojemu w każdym języku: 11.7 MB, 11,7 MB, 11,7 Mo; po arabsku MB, jak w programie. */
export const megabytes = (lang, n, digits = 0) =>
  new Intl.NumberFormat(latin(lang), {
    style: 'unit',
    unit: 'megabyte',
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  })
    .format(n)
    .replace('م.ب', 'MB')
    .replace(/\s/, '\u00a0');

const ZNAKI = {
  graj: '<path fill="currentColor" d="M7 3.6v16.8a1 1 0 0 0 1.5.9l14-8.4a1 1 0 0 0 0-1.8l-14-8.4A1 1 0 0 0 7 3.6Z"/>',
  pauza: '<path fill="currentColor" d="M5 3h5v18H5zM14 3h5v18h-5z"/>',
  pobierz:
    '<path fill="none" stroke="currentColor" stroke-width="2.4" d="M12 2v14M5.5 10 12 16.5 18.5 10M3 21.5h18"/>',
  lupa: '<g fill="none" stroke="currentColor" stroke-width="2.2"><circle cx="10.5" cy="10.5" r="7"/><path d="m16 16 5.5 5.5"/></g>',
};
export const icon = (id) =>
  `<svg class="ikona i-${id}" viewBox="0 0 24 24" aria-hidden="true">${ZNAKI[id]}</svg>`;

/** Szkielet strony; `langs` to języki, w których istnieje. Menu w pozostałych prowadzi na ich stronę główną. */
export function layout({
  t,
  lang,
  page,
  title,
  description,
  body,
  kind,
  langs = Object.keys(LANGS),
  image = '/img/social.jpg',
  head = '',
  script = '',
}) {
  const root = LANGS[lang];
  const url = (l) => ORIGIN + LANGS[l] + page;
  const english = lang === 'en' ? '' : ' hreflang="en"';
  const { nawig, stopka } = t;
  const changes = /<a>(.+?)<\/a>/.exec(t.pobierz.wydano)[1];
  const menu = [
    [`${root}features/`, nawig.funkcje, 'features/'],
    [`${root}compare/`, nawig.porownanie, 'compare/'],
    [`${root}spotify/`, nawig.spotify, 'spotify/'],
    ['/help/', nawig.pomoc, 'help/', english],
    [DISCORD, 'Discord'],
    [REPO, 'GitHub'],
  ]
    .map(
      ([href, name, p, more = '']) =>
        `<li><a href="${href}"${more}${p === page ? ' aria-current="page"' : ''}>${name}</a></li>`
    )
    .join('');
  const languages = Object.entries(LANGS)
    .map(
      ([l, r]) =>
        `<li><a href="${r}${langs.includes(l) ? page : ''}" hreflang="${l}" lang="${l}"${l === lang ? ' aria-current="true"' : ''}>${t.names[l]}</a></li>`
    )
    .join('');
  const guides = Object.entries(GUIDES)
    .filter(([, names]) => names[lang])
    .map(([slug, names]) => `<li><a href="${root}${slug}/">${names[lang]}</a></li>`)
    .join('');
  const karta = {
    component: {
      type: 17,
      accent_color: 0xee3d12,
      components: [
        { type: 12, items: [{ media: { url: ORIGIN + image } }] },
        { type: 10, content: `## [${plain(title)}](${url(lang)})\n${plain(description)}` },
        {
          type: 1,
          components: [
            [nawig.pobierz, `${ORIGIN}${root}#pobierz`],
            [changes, `${ORIGIN}/changelog/`],
            [stopka.kod, REPO],
          ].map(([label, cel]) => ({ type: 2, style: 5, label: plain(label), url: cel })),
        },
      ],
    },
  };
  return `<!doctype html>
<html lang="${lang}" dir="${lang === 'ar' ? 'rtl' : 'ltr'}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${title}</title>
<meta name="description" content="${description}">
<meta name="robots" content="max-image-preview:large">
<meta name="color-scheme" content="dark">
<meta name="theme-color" content="#03040d">
<link rel="canonical" href="${url(lang)}">
${langs.map((l) => `<link rel="alternate" hreflang="${l}" href="${url(l)}">`).join('\n')}
<link rel="alternate" hreflang="x-default" href="${url('en')}">
<link rel="alternate" type="text/markdown" href="/llms.txt">
<meta property="og:type" content="website">
<meta property="og:site_name" content="${NAME}">
<meta property="og:title" content="${title}">
<meta property="og:description" content="${description}">
<meta property="og:url" content="${url(lang)}">
<meta property="og:image" content="${ORIGIN}${image}">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta name="twitter:card" content="summary_large_image">
<script id="discord:component-embed" type="application/json">${JSON.stringify(karta).replace(/</g, '\\u003c')}</script>
<link rel="icon" href="/img/icon.png" type="image/png">
<link rel="preload" href="/fonts/tiktok-latin.woff2" as="font" type="font/woff2" crossorigin>
<link rel="preload" href="/img/slonce.webp" as="image" type="image/webp">
<link rel="stylesheet" href="/style.css">
${head}</head>
<body class="${kind}">
<a class="pomin" href="#tresc">${t.pomin}</a>
<div class="niebo" aria-hidden="true"><img src="/img/slonce.webp" width="1600" height="1600" alt=""></div>
<header class="gora">
<a class="znak" href="${root}" aria-label="Zenith"><img src="/img/icon.png" width="32" height="32" alt=""><span>Zenith</span></a>
<nav aria-label="${t.menu}"><ul class="linki">${menu}</ul><details class="menu" name="gora"><summary>${t.menu}</summary><ul>${menu}</ul></details></nav>
<details class="jezyki" name="gora"><summary><span class="tylko-czytnik">${t.jezyk}: </span><span class="nazwa">${t.name}</span></summary><ul>${languages}</ul></details>
<a class="przycisk maly" href="${root}#pobierz">${nawig.pobierz}</a>
</header>
${body}
<footer class="stopka">
<ul><li><a href="${REPO}">${stopka.kod}</a></li><li><a href="${REPO}/discussions">${stopka.rozmowy}</a></li><li><a href="${DISCORD}">Discord</a></li><li><a href="/privacy/"${english}>${stopka.prywatnosc}</a></li><li><a href="/changelog/"${english}>${changes}</a></li><li><a href="https://buymeacoffee.com/tonieninja">${stopka.kawa}</a></li><li><a href="${REPO}/blob/main/LICENSE">${stopka.licencja}</a></li><li><a href="${REPO}/blob/main/CODE_SIGNING.md"${english}>Code signing policy</a></li></ul>
${guides && `<ul class="poradniki">${guides}</ul>\n`}<p>${stopka.zastrzezenie}</p>
<p>${stopka.zmyslone} ${stopka.zdjecie}</p>
</footer>
${script}</body>
</html>
`;
}

/** Podstrona: Słońce nad nagłówkiem, a pod nim treść. */
export const subpage = ({
  title,
  description,
  heading,
  intro,
  content,
  inside = '',
  head = '',
  ...rest
}) =>
  layout({
    ...rest,
    title: title ?? `${plain(heading)} | ${heading.includes(NAME) ? 'YouTube Music' : NAME}`,
    description: description ?? plain(intro),
    head: `${ld({
      '@type': 'BreadcrumbList',
      itemListElement: [
        [NAME, LANGS[rest.lang]],
        [plain(heading), LANGS[rest.lang] + rest.page],
      ].map(([name, path], i) => ({
        '@type': 'ListItem',
        position: i + 1,
        name,
        item: ORIGIN + path,
      })),
    })}${head}`,
    kind: 'pod',
    body: `<main id="tresc" class="podstrona ${inside}"><div class="szczyt"><h1>${heading.replace(/\(?ytm-rs\)?/, `<span class="cale">$&</span>`)}</h1><p class="wstep">${intro}</p></div>
<div class="kartka">${content}</div></main>`,
  });
