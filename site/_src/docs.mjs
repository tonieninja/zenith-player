import { posix } from 'node:path';
import { html, layout, LANGS, REPO } from './layout.mjs';

const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
const slug = (s) =>
  s
    .toLowerCase()
    .replace(/[^\w\s-]/g, '')
    .trim()
    .replace(/\s+/g, '-');

/** Adres z dokumentu w repo: strony mające swój odpowiednik zostają na stronie, reszta prowadzi na GitHuba. */
function target(href, file, pages) {
  if (/^https?:|^#/.test(href)) return href;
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
        ? `<code>${esc(part.slice(1, -1))}</code>`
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
        `<div class="scroll"><table><thead><tr>${head.map((h) => `<th scope="col">${put(h)}</th>`).join('')}</tr></thead><tbody>${body
          .map((r) => `<tr>${r.map((c) => `<td>${put(c)}</td>`).join('')}</tr>`)
          .join('')}</tbody></table></div>`
      );
    } else if (lines[0].startsWith('- ')) {
      const items = block.split(/\n(?=- )/).map((i) => i.slice(2).replace(/\n\s*/g, ' '));
      out.push(`<ul>${items.map((i) => `<li>${put(i)}</li>`).join('')}</ul>`);
    } else if (/^(#|>|```|\d+\. |\* |!\[|<)/.test(lines[0])) {
      throw new Error(`${file}: nieobsługiwany blok „${lines[0].slice(0, 40)}”`);
    } else out.push(`<p>${put(lines.join(' '))}</p>`);
  }
  return out.join('\n');
}

/** Strona z dokumentu w repo, tylko po angielsku, żeby nie powstała druga wersja polityki albo pomocy. */
export function doc({ t, page, title, description, source, file, pages }) {
  const body = html`<article class="panel front doc">
    ${markdown(source, file, pages).replace('<h1 ', () => '<h1 class="doc-title" ')}
  </article>`;
  return layout({ t, lang: 'en', page, langs: ['en'], title, description, body });
}

/** GitHub Pages podaje ją dla każdego nieznanego adresu; język bierze z początku ścieżki. */
export function notFound({ texts }) {
  const t = texts.en;
  const strings = Object.fromEntries(
    Object.entries(texts).map(([l, x]) => [l, { ...x.lost, path: LANGS[l] }])
  );
  const body = html`
    <section class="panel front doc" id="lost">
      <p class="spec">404</p>
      <h1 class="doc-title">${t.lost.heading}</h1>
      <p class="lead">${t.lost.text}</p>
      <p><a class="btn" href="/">${t.lost.home}</a></p>
    </section>
    <script>
      (() => {
        const texts = ${JSON.stringify(strings).replaceAll('<', '\\u003c')};
        const lang = Object.keys(texts).find(
          (l) => texts[l].path !== '/' && location.pathname.startsWith(texts[l].path)
        );
        if (!lang) return;
        const { title, heading, text, home, path } = texts[lang];
        document.documentElement.lang = lang;
        document.title = title;
        const box = document.getElementById('lost');
        box.querySelector('h1').textContent = heading;
        box.querySelector('.lead').textContent = text;
        Object.assign(box.querySelector('.btn'), { textContent: home, href: path });
      })();
    </script>
  `;
  return layout({
    t,
    lang: 'en',
    page: '404.html',
    langs: ['en'],
    title: t.lost.title,
    description: t.lost.text,
    body,
  }).replace(
    '<link rel="canonical"',
    () => '<meta name="robots" content="noindex" />\n<link rel="canonical"'
  );
}
