import { icon, links, NAME, REPO, subpage } from './layout.mjs';

export function features({ t, lang }) {
  const { lista } = t;
  const item = ([name, text], g, i) =>
    `<li${lang === 'en' ? '' : ` data-en="${t.enItems[g][1][i].join(' ')}"`}><b>${name}</b> ${text}</li>`;
  return subpage({
    t,
    lang,
    page: 'features/',
    heading: lista.h2,
    title: `${t.nawig.funkcje} | ${NAME}, YouTube Music`,
    intro: links(lista.reszta, `${REPO}/blob/main/docs/FEATURES.md`),
    description: `${NAME}, YouTube Music: ${lista.grupy.map(([name]) => name).join(', ')}.`,
    content: `
<div class="szukacz" role="search" hidden><label for="szukaj">${lista.podpis}</label>
${icon('lupa')}<input id="szukaj" type="search" placeholder="${lista.przyklad}" autocomplete="off" autocapitalize="off" spellcheck="false"><output for="szukaj"></output></div>
<p class="brak" hidden>${links(lista.brak, `${REPO}/discussions`)}</p>
<div class="grupy">${lista.grupy
      .map(
        ([name, items], g) =>
          `<section><h2>${name}</h2><ul class="czyste">${items.map((x, i) => item(x, g, i)).join('')}</ul></section>`
      )
      .join('\n')}</div>`,
    script: '<script type="module" src="/szukaj.js"></script>\n',
  });
}
