import { LANGS, links, subpage } from './layout.mjs';

const PRIVACY = 'https://www.spotify.com/account/privacy/';

export function moving({ t, lang }) {
  const s = t.spotify;
  return subpage({
    t,
    lang,
    page: 'spotify/',
    heading: s.h1,
    intro: s.wstep,
    description: s.opis,
    content: `
<h2>${s.drogi}</h2>
<ul class="droga czyste">${s.sposoby
      .map(
        ([name, text], i) => `<li><h3>${name}</h3><p>${i ? text : links(text, PRIVACY)}</p></li>`
      )
      .join('')}</ul>
<h2>${s.dalej}</h2>
${s.kroki.map((x) => `<p>${x}</p>`).join('\n')}
<h2>${s.inne}</h2><p>${s.zrodla}</p>
<a class="przycisk" href="${LANGS[lang]}#pobierz">${t.hero.pobierz}</a>`,
  });
}
