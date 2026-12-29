import { day, LANGS, links, REPO, subpage } from './layout.mjs';

export function compare({ t, lang }) {
  const p = t.porownanie;
  const { checked, versions, repos } = t.compared;
  const others = Object.entries(versions).map(
    (v, i) => `<a href="https://github.com/${repos[i]}">${v.join(' ')}</a>`
  );
  const head = [p.co, 'Zenith', ...others];
  // na telefonie widać jednego rywala naraz
  const wybor = `<fieldset class="rywale"><legend class="tylko-czytnik">${p.h1}</legend>${Object.keys(
    versions
  )
    .map(
      (v, i) =>
        `<label class="preset"><input class="tylko-czytnik" type="radio" name="rywal" id="rywal-${i + 3}"${i ? '' : ' checked'}>${v}</label>`
    )
    .join('')}</fieldset>`;
  const table = `<div class="przewin" tabindex="0" role="region" aria-label="${p.h1}"><table><thead><tr>${head.map((h) => `<th scope="col">${h}</th>`).join('')}</tr></thead><tbody>${p.wiersze
    .map(
      ([name, ...cells]) =>
        `<tr><th scope="row">${name}</th>${cells.map((c) => `<td>${c}</td>`).join('')}</tr>`
    )
    .join('')}</tbody></table></div>`;
  return subpage({
    t,
    lang,
    page: 'compare/',
    heading: p.h1,
    intro: p.wstep,
    description: p.opis,
    inside: 'porownanie',
    content: `
${wybor}
${table}
<p>${p.data.replace('{data}', day(lang, checked))}</p>
<h2>${p.ktory}</h2>
${p.wybor.map(([name, why]) => `<h3>${name}</h3><p>${why}</p>`).join('\n')}
<h2 id="pomiar">${p.jak}</h2>
<p>${t.waga.pomiar}${t.draft ? ` ${t.waga.robocze}` : ''}</p>
<p>${links(p.blad, `${REPO}/issues/new/choose`)}</p>
<a class="przycisk" href="${LANGS[lang]}#pobierz">${t.hero.pobierz}</a>`,
  });
}
