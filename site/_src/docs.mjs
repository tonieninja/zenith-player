import { posix } from 'node:path';
import { faq, layout, LANGS, ld, links, NAME, REPO, subpage } from './layout.mjs';

const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
const slug = (s) =>
  s
    .toLowerCase()
    .replace(/[^\w\s-]/g, '')
    .trim()
    .replace(/\s+/g, '-');

/** Adres z dokumentu w repo: strony mające swój odpowiednik zostają na stronie, reszta prowadzi na GitHuba. */
function target(href, file, pages) {
  if (/^https?:|^[#/]/.test(href)) return href;
  const [path, hash] = href.split('#');
  const full = posix.join(posix.dirname(file), path);
  return (pages[full] ?? `${REPO}/blob/main/${full}`) + (hash ? `#${hash}` : '');
}

function inline(text, file, pages) {
  // kod w grawisach wychodzi przed resztą, bo podkreślenia i gwiazdki w nim nic nie znaczą
  return text
    .split(/(`[^`]+`)/)
    .map((part) =>
      part.startsWith('`')
        ? // na telefonie ścieżka łamie się po ukośniku, a nie w środku nazwy
          `<code>${esc(part.slice(1, -1)).replace(/[\\/]/g, '$&<wbr>')}</code>`
        : esc(part)
            .replace(
              /\[([^\]]+)\]\(([^)]+)\)/g,
              (_, label, href) => `<a href="${target(href, file, pages)}">${label}</a>`
            )
            .replace(/\*\*([^*]+)\*\*/g, (_, s) => `<strong>${s}</strong>`)
            .replace(/(^|[^\w])_([^_]+)_(?!\w)/g, (_, pre, s) => `${pre}<em>${s}</em>`)
    )
    .join('');
}

/**
 * Markdown w zakresie, którego używają PRIVACY.md i TROUBLESHOOTING.md: nagłówki, akapity, listy i tabele.
 * Nieznany blok zatrzymuje budowanie, żeby strona nie pokazała surowej składni.
 */
export function markdown(source, file, pages = {}) {
  const put = (s) => inline(s.trim(), file, pages);
  const out = [];
  for (const block of source
    .replace(/\r/g, '')
    // nagłówek-obrazek jest tylko dla GitHuba, strona ma własny
    .replace(/^# !\[([^\]]+)\]\([^)]+\)/, '# $1')
    .trim()
    .split(/\n{2,}/)) {
    const lines = block.split('\n');
    const heading = /^(#{1,3}) (.+)$/.exec(lines[0]);
    if (heading && lines.length === 1) {
      const n = heading[1].length;
      out.push(`<h${n} id="${slug(heading[2])}">${put(heading[2])}</h${n}>`);
    } else if (lines[0].startsWith('|')) {
      const rows = lines.map((l) => l.replace(/^\||\|$/g, '').split('|'));
      const [head, , ...body] = rows;
      out.push(
        `<div class="przewin" tabindex="0"><table><thead><tr>${head.map((h) => `<th scope="col">${put(h)}</th>`).join('')}</tr></thead><tbody>${body
          .map((r) => `<tr>${r.map((c) => `<td>${put(c)}</td>`).join('')}</tr>`)
          .join('')}</tbody></table></div>`
      );
    } else if (lines[0].startsWith('- ')) {
      const items = block.split(/\n(?=- )/).map((i) => i.slice(2).replace(/\n\s*/g, ' '));
      out.push(`<ul>${items.map((i) => `<li>${put(i)}</li>`).join('')}</ul>`);
    } else if (lines[0].startsWith('1. ')) {
      const items = block
        .split(/\n(?=\d+\. )/)
        .map((i) => i.replace(/^\d+\. /, '').replace(/\n\s*/g, ' '));
      out.push(`<ol>${items.map((i) => `<li>${put(i)}</li>`).join('')}</ol>`);
    } else if (/^(#|>|```|\d+\. |\* |!\[|<)/.test(lines[0])) {
      throw new Error(`${file}: nieobsługiwany blok „${lines[0].slice(0, 40)}”`);
    } else out.push(`<p>${put(lines.join(' '))}</p>`);
  }
  return out.join('\n');
}

/** Strona z dokumentu w repo, tylko po angielsku, żeby nie powstała druga wersja polityki albo pomocy. */
export function doc({ t, page, title, description, source, file, pages }) {
  const [, heading, content] = /^<h1[^>]*>(.+?)<\/h1>\n([\s\S]+)$/.exec(
    markdown(source, file, pages)
  );
  return subpage({
    t,
    lang: 'en',
    page,
    langs: ['en'],
    title,
    description,
    heading,
    intro: description,
    content,
    inside: 'dokument',
  });
}

/** Poradnik: pierwszy akapit jest wstępem i opisem, a nagłówki ze znakiem zapytania idą też do danych FAQPage. */
export function guide({ t, lang, page, langs, source, file, data = '' }) {
  const [, heading, intro, content] = /^<h1[^>]*>(.+?)<\/h1>\n<p>(.+?)<\/p>\n([\s\S]+)$/.exec(
    markdown(source, file)
  );
  const questions = [...content.matchAll(/<h2[^>]*>([^<]+\?)<\/h2>\n([\s\S]*?)(?=\n<h2|$)/g)].map(
    ([, q, a]) => [q, a]
  );
  return subpage({
    t,
    lang,
    page,
    langs,
    heading,
    intro,
    content: `${content}
<a class="przycisk" href="${LANGS[lang]}#pobierz">${t.hero.pobierz}</a>`,
    inside: 'dokument',
    head: ld(faq(questions)) + data,
  });
}

/**
 * GitHub Pages podaje tę stronę dla każdego nieznanego adresu, więc język wybiera przeglądarka:
 * najpierw z początku ścieżki, potem z ustawień. Menu i stopkę bierze ze strony głównej w tym języku.
 */
async function localize(texts) {
  const codes = Object.keys(texts);
  const match = (x) =>
    codes.find((l) => l.toLowerCase() === x) ??
    (/^zh-(tw|hk|mo|hant)/.test(x)
      ? 'zh-TW'
      : codes.find((l) => l.split('-')[0] === x.split('-')[0]));
  const lang =
    codes.find((l) => location.pathname.startsWith(`/${l.toLowerCase()}/`)) ??
    navigator.languages.map((x) => match(x.toLowerCase())).find(Boolean);
  if (!lang || lang === 'en') return;
  const $ = (s, from = document) => from.querySelector(s);
  document.documentElement.lang = lang;
  document.documentElement.dir = lang === 'ar' ? 'rtl' : 'ltr';
  [$('h1').textContent, $('.wstep').innerHTML] = texts[lang];
  document.title = `${texts[lang][0]} | Zenith Player`;
  const html = await (await fetch(`/${lang.toLowerCase()}/`)).text();
  const home = new DOMParser().parseFromString(html, 'text/html');
  for (const s of ['.pomin', '.gora', '.stopka']) $(s).replaceWith($(s, home));
}

export function notFound({ texts }) {
  const strings = Object.fromEntries(
    Object.entries(texts).map(([l, { zgubiona: z }]) => [l, [z.h1, links(z.p, LANGS[l])]])
  );
  const [heading, text] = strings.en;
  return layout({
    t: texts.en,
    lang: 'en',
    page: '404.html',
    langs: ['en'],
    title: `${heading} | ${NAME}`,
    description: heading,
    kind: 'pod blad',
    head: '<meta name="robots" content="noindex">\n',
    body: `<main id="tresc" class="podstrona zgubiona"><div class="szczyt"><h1>${heading}</h1><p class="wstep">${text}</p></div></main>`,
    script: `<script type="module">(${localize})(${JSON.stringify(strings).replaceAll('<', '\\u003c')})</script>\n`,
  });
}
