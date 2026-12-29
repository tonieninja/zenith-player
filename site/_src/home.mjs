import {
  day,
  DISCORD,
  faq,
  icon,
  LANGS,
  layout,
  ld,
  links,
  megabytes,
  NAME,
  number,
  ORIGIN,
  plain,
  REPO,
} from './layout.mjs';

const STYLES = [
  'zenith',
  'coral',
  'fjord',
  'pixel',
  'contrast',
  'mono',
  'gazette',
  'brut',
  'glass',
  'hifi',
  'mochi',
  'blueprint',
];
const BANDS = [25, 40, 63, 100, 160, 250, 400, 630, 1000, 1600, 2500, 4000, 6300, 10000, 16000];

/** Funkcje wymienione z nazwy: [grupa, miejsce w spisie z podstrony]. */
const NAMES = [
  [4, 3],
  [5, 0],
  [0, 5],
  [4, 1],
  [3, 3],
  [0, 4],
  [0, 10],
  [2, 1],
  [0, 13],
  [4, 7],
  [6, 6],
];
/** Funkcje pokazane oknem programu: [klasa, grupa, miejsce w spisie, zrzuty]. */
const SHOTS = [
  ['uklady', 6, 0, 'layout/poster', 'layout/shelf', 'layout/text'],
  ['szukanie', 0, 1, 'rooms/search'],
  ['nakladka', 1, 4, 'layout/overlay'],
  ['podsumowanie', 3, 10, 'rooms/recap'],
  ['barwy', 6, 1, 'layout/cinema'],
];

/** Pliki z tekstów „pobierz.grupy” i końcówki ich nazw w wydaniu. */
export const FILES = {
  'win-x64': 'x64-setup.exe',
  'win-x64-p': 'x64_portable.exe',
  'win-arm': 'arm64-setup.exe',
  'win-arm-p': 'arm64_portable.exe',
  'win-x86': 'x86-setup.exe',
  'win-x86-p': 'x86_portable.exe',
  deb: 'amd64.deb',
  rpm: '1.x86_64.rpm',
  arch: 'x86_64.pkg.tar.zst',
  appimage: 'amd64.AppImage',
  'deb-arm': 'arm64.deb',
  'rpm-arm': '1.aarch64.rpm',
  'appimage-arm': 'aarch64.AppImage',
  dmg: 'universal.dmg',
};

const file = ([id, name]) =>
  `<li><a href="#" data-asset="${FILES[id]}">${name}</a> <span data-size="${FILES[id]}"></span></li>`;
const shot = (name, w, h, alt) =>
  `<img src="/img/${name}.webp" width="${w}" height="${h}" alt="${alt}" loading="lazy" decoding="async">`;

/** Program w danych dla wyszukiwarek; ten sam opis stoi na stronie głównej i na stronie z faktami. */
export const app = ({ t, release }) => ({
  '@type': 'SoftwareApplication',
  '@id': `${ORIGIN}/#app`,
  name: NAME,
  alternateName: ['Zenith', 'zenith-player'],
  applicationCategory: 'MultimediaApplication',
  applicationSubCategory: 'YouTube Music player',
  operatingSystem: 'Windows 10, Windows 11, Linux, macOS 11',
  softwareVersion: t.version,
  datePublished: release.published_at,
  description: t.opis,
  featureList: [...SHOTS.map(([, g, i]) => [g, i]), ...NAMES].map(([g, i]) =>
    plain(t.lista.grupy[g][1][i][0])
  ),
  inLanguage: Object.keys(LANGS),
  url: `${ORIGIN}/`,
  downloadUrl: `${REPO}/releases/tag/${release.tag_name}`,
  image: `${ORIGIN}/img/social.jpg`,
  screenshot: `${ORIGIN}/img/window.webp`,
  sameAs: [REPO, DISCORD],
  author: {
    '@type': 'Person',
    name: 'tonieninja',
    url: 'https://github.com/tonieninja',
    sameAs: ['https://www.tiktok.com/@tonieninja', 'https://buymeacoffee.com/tonieninja'],
  },
  license: 'https://www.gnu.org/licenses/agpl-3.0.html',
  isAccessibleForFree: true,
  offers: { '@type': 'Offer', price: '0', priceCurrency: 'USD' },
});

export function home({ t, lang, release, checked }) {
  const { hero, waga, muzyka, tekst, wyglad, dzwiek, pudelko, lista, pytania, pobierz } = t;
  const root = LANGS[lang];
  // liczba i jednostka stoją w osobnej, wielkiej linii, więc nagłówek musi się nimi kończyć
  const [, przed, ile, jednostka] = /^(.+?)&nbsp;\u2066?(\d+)&nbsp;(\p{L}+)\u2069?$/u.exec(hero.h1);
  // szerokość napisu w literach łacińskich; znaki wschodnioazjatyckie są o ponad połowę szersze
  const szer = (napis) => [...plain(napis)].reduce((n, z) => n + (z > '\u2e80' ? 1.6 : 1), 0);
  // w piśmie od prawej łacińskie słowa muszą zostać w jednym pudełku, inaczej zamienią się miejscami
  const slowa = plain(przed).split(lang === 'ar' ? /(?<![A-Za-z]) | (?![A-Za-z])/ : ' ');
  const hz = (n) => (n < 1000 ? `${n} Hz` : `${number(lang, n / 1000)} kHz`);
  const ramka = (b) =>
    `<p class="ile-${b}" data-mb="${t.heights[b]}"><b><bdi>${megabytes(lang, t.heights[b])}</bdi></b> ${waga.bloki[b]}</p>`;

  // pliki na ARM i 32 bity są pod rozwijaną linią, reszta od razu
  const pliki = ([g, [name, files]]) => {
    const [rzadkie, zwykle] = [true, false].map((x) =>
      Object.entries(files).filter(([id]) => /arm|x86/.test(id) === x)
    );
    const scoop =
      g === 'windows'
        ? `<p>${pobierz.scoop} <code>scoop bucket add zenith https://github.com/tonieninja/scoop-zenith</code> <code>scoop install zenith/zenith</code></p>`
        : '';
    const brew =
      g === 'mac'
        ? `<p>${pobierz.brew} <code>brew install --cask tonieninja/tap/zenith-player</code></p>`
        : '';
    return `<div id="${g}"><h3>${name}</h3><ul>${zwykle.map(file).join('')}</ul>${
      rzadkie.length
        ? `<details><summary>${scoop ? 'ARM, 32-bit' : 'ARM64'}</summary><ul>${rzadkie.map(file).join('')}</ul></details>`
        : ''
    }${scoop}${brew}</div>`;
  };

  const kropka = { ja: '。', 'zh-CN': '。', 'zh-TW': '。', hi: '। ', th: ' ' }[lang] ?? '. ';

  const body = `<main id="tresc">
<div class="otwarcie">
<div class="scena">
<section class="hero">
<h1 aria-label="${plain(hero.h1)}" style="--znakow:${szer(przed)}"><span class="przed">${slowa
    .map((s, i) => `<span class="slowo" style="--n:${i}">${s}</span>`)
    .join(' ')}</span>
<span class="ile" dir="ltr"><span class="slowo" style="--n:${slowa.length}">${ile}</span><span class="mb"><span class="slowo" style="--n:${slowa.length + 1}">${jednostka}</span><small>RAM</small></span></span></h1>
<p class="lead">${hero.lead}</p>
<div class="oferta">
<a class="przycisk" id="glowny" href="#pobierz">${icon('pobierz')}<span>${hero.pobierz}</span></a>
<p id="pod-glownym" role="status"><a href="/changelog/"${lang === 'en' ? '' : ' hreflang="en"'}>${/<a>(.+?)<\/a>/.exec(pobierz.wydano)[1]}</a> <a href="#pobierz">${hero.inne}</a></p>
</div>
<figure class="podglad"><img src="/img/layout/mini-lyrics.webp" width="836" height="340" alt="${tekst.okna[0]}"></figure>
</section>
<section class="skala" aria-label="${waga.skala}">
<div class="ramka">${ramka('przegladarka')}<a href="${root}compare/#pomiar">${waga.jak}</a></div>
${ramka('zenith')}
<figure class="okno"><img src="/img/window.webp" width="1600" height="900" alt="${hero.okno}"></figure>
</section>
</div></div>

<section class="muzyka" id="muzyka">
<div class="slowa"><h2>${muzyka.h2}</h2><p>${links(muzyka.p, `${root}spotify/`)}</p></div>
<figure>${shot('rooms/library', 1280, 800, muzyka.okno)}</figure>
</section>

<section class="tekst" id="tekst">
<div class="okienka"><figure class="zblizenie"><img src="/img/window.webp" width="1600" height="900" alt="" loading="lazy" decoding="async"></figure>
<figure class="mini">${shot('layout/mini-lyrics', 836, 340, tekst.okna[0])}</figure>
<figure class="kwadrat">${shot('layout/mini-card', 576, 576, tekst.okna[1])}</figure></div>
<div class="slowa"><h2>${lista.grupy[1][1][0][0]}</h2><p>${tekst.p}</p></div>
</section>

<section class="dzwiek" id="dzwiek"><div class="kadr">
<div class="slowa"><h2>${lista.grupy[4][1][0][0]}</h2><p>${dzwiek.p}</p>
<div class="stery" hidden><button class="przycisk" type="button" data-pauza="${dzwiek.pauza}" aria-label="${dzwiek.graj}">${icon('graj')}${icon('pauza')}<span class="gdy-stoi">${dzwiek.graj}</span><span class="gdy-gra">${dzwiek.pauza}</span></button>
<div role="group" aria-label="${dzwiek.ustawienia}">${dzwiek.presety.map((n, i) => `<button class="preset" type="button" aria-pressed="${!i}">${n}</button>`).join('')}</div></div></div>
<div class="pasma">${BANDS.map((n) => `<label><input type="range" min="-12" max="12" step="1" value="0" aria-label="${dzwiek.pasmo.replace('{hz}', hz(n))}" disabled><span aria-hidden="true">${n < 1000 ? n : `${number(lang, n / 1000)}k`}</span></label>`).join('')}</div>
</div></section>

<section class="wyglad" id="wyglad">
<h2>${wyglad.h2}</h2>
<div class="lustro" role="img" aria-label="${wyglad.alt}"></div>
<div class="szafa"><fieldset class="style"><legend class="tylko-czytnik">${wyglad.wybor}</legend>${STYLES.map((s, i) => `<label><input type="radio" name="styl" value="${s}"${s === 'glass' ? ' checked' : ''}><i style="--i:${i}"></i><span>${wyglad.style[i]}</span></label>`).join('')}</fieldset>
<fieldset class="pora"><legend class="tylko-czytnik">${wyglad.pokaz}</legend>${['light', 'dark'].map((p, i) => `<label><input type="radio" name="pora" value="${p}"${i ? ' checked' : ''}><span>${wyglad.pora[i]}</span></label>`).join('')}</fieldset></div>
</section>

<section class="pudelko" id="pudelko">
<h2>${pudelko}</h2>
<div class="okna">${SHOTS.map(([klasa, g, i, ...zrzuty]) => {
    const [nazwa, opis] = lista.grupy[g][1][i];
    return `<figure class="${klasa}"><div>${zrzuty.map((z) => shot(z, 1280, klasa === 'nakladka' ? 320 : 800, '')).join('')}</div><figcaption><h3>${nazwa}</h3><p>${opis}</p></figcaption></figure>`;
  }).join('')}</div>
<ul>${NAMES.map(([g, i]) => `<li>${lista.grupy[g][1][i][0]}</li>`).join('')}</ul>
<p>${links(lista.reszta, `${root}features/`)}</p>
</section>

<section class="pytania" id="pytania">
<h2>${pytania.h2}</h2>
<div>${links(
    pytania.lista
      .map(
        ([q, a]) =>
          `<details><summary>${q}</summary>${a.map((x) => `<p>${x}</p>`).join('')}</details>`
      )
      .join('\n'),
    '/privacy/',
    REPO,
    DISCORD,
    `${REPO}/issues`
  )}</div>
</section>

<div id="download"></div>
<section class="pobierz" id="pobierz">
<div class="horyzont">
<div class="slowa"><h2>${pobierz.h2}</h2>
<p class="also">${links(pobierz.wydano.replace('{data}', day(lang, release.published_at)), '/changelog/')}</p>
${checked ? `<p class="also">${pobierz.sprawdzone.replace('{data}', day(lang, checked))}</p>` : ''}</div>
<div class="pliki">${Object.entries(pobierz.grupy).map(pliki).join('')}</div>
<details class="ostrzezenie" id="ostrzezenie"><summary>${plain(hero.podpis)}</summary><p>${pobierz.ostrzezenie.p}</p>
<dl>${pobierz.ostrzezenie.lista.map(([a, b]) => `<div><dt>${a}</dt><dd>${b}</dd></div>`).join('')}</dl>
<p>${pobierz.ostrzezenie.sprawdz}</p>
<p><a href="${REPO}/releases">${pobierz.wszystkie}</a></p>
<p><a href="${REPO}/blob/main/CODE_SIGNING.md" hreflang="en" lang="en">Code signing policy</a></p></details>
</div>
</section>
</main>`;

  const site = {
    '@type': 'WebSite',
    name: NAME,
    alternateName: ['Zenith', 'zenithplayer.me'],
    url: `${ORIGIN}/`,
  };
  return layout({
    t,
    lang,
    page: '',
    title: t.tytul,
    description: t.opis,
    kind: 'glowna',
    body,
    head: ld({
      '@graph': [site, app({ t, release }), faq(pytania.lista.map(([q, a]) => [q, a.join(' ')]))],
    }),
    script: `<script type="application/json" id="dane">${JSON.stringify({ systemy: t.systemy, skopiowano: t.skopiowano, kropka, poKliknieciu: pobierz.ostrzezenie.lista.map(([, b]) => plain(b)) }).replace(/</g, '\\u003c')}</script>
<link rel="modulepreload" href="/slonce.js">
<script type="module" src="/main.js"></script>
`,
  });
}
