import { day, html, layout, links, repo, LANGS } from './layout.mjs';

// wydania, których pliki i kod były sprawdzane; przy następnym przeglądzie zmienia się też liczby w text/*.json
export const CHECKED = { date: '2026-12-12', pear: '3.12.1', ytm: '0.4.2' };
const PEAR = 'https://github.com/pear-devs/pear-desktop';
const YTM = 'https://github.com/grapedjuice/ytm-rs';
// odnośniki w kolejnych akapitach metody
const METHOD_LINKS = [
  [],
  [repo('/tree/main/scripts/bench#readme')],
  [],
  [repo('/issues/new/choose')],
];

export function compare({ t, lang }) {
  const c = t.compare;
  const names = ['Zenith', 'Pear Desktop', 'ytm-rs'];
  const cell = (text) => text.replaceAll('{yes}', c.yes).replaceAll('{no}', c.no);
  const dated = c.dated
    .replace('{date}', day(lang, CHECKED.date))
    .replace('{pear}', `<a href="${PEAR}/releases/tag/v${CHECKED.pear}">${CHECKED.pear}</a>`)
    .replace('{ytm}', `<a href="${YTM}/releases/tag/v${CHECKED.ytm}">${CHECKED.ytm}</a>`);

  const body = html`
    <article class="panel front doc" aria-labelledby="title">
      <h1 class="doc-title" id="title">${c.heading}</h1>
      <p class="lead">${c.intro}</p>
      <p class="spec">${dated}</p>

      <table class="versus">
        <thead>
          <tr>
            <th scope="col">${c.feature}</th>
            ${names.map((n) => `<th scope="col">${n}</th>`)}
          </tr>
        </thead>
        <tbody>
          ${Object.values(c.rows).map(
            ([what, ...cells]) =>
              `<tr><th scope="row">${what}</th>${cells
                .map((text, i) => `<td data-name="${names[i]}">${cell(text)}</td>`)
                .join('')}</tr>`
          )}
        </tbody>
      </table>

      <h2>${c.pickTitle}</h2>
      <dl class="pick">${c.pick.map(([name, why]) => `<dt>${name}</dt><dd>${why}</dd>`)}</dl>

      <h2 id="method">${c.methodTitle}</h2>
      ${c.method.map((p, i) => `<p>${links(p, ...METHOD_LINKS[i])}</p>`)}

      <p><a class="btn" href="${LANGS[lang]}#download">${c.back}</a></p>
    </article>
  `;
  return layout({ t, lang, page: 'compare/', title: c.title, description: c.description, body });
}
