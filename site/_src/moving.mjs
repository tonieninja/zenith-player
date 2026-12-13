import { html, layout, links, LANGS } from './layout.mjs';

const PRIVACY = 'href="https://www.spotify.com/account/privacy/"';

/** „Przejdź ze Spotify”: skąd wziąć swoje listy i co się z nimi dzieje po drodze. */
export function moving({ t, lang }) {
  const m = t.moving;
  const body = html`
    <article class="panel front doc" aria-labelledby="title">
      <h1 class="doc-title" id="title">${m.heading}</h1>
      <p class="lead">${m.intro}</p>

      <h2>${m.waysTitle}</h2>
      <dl class="pick">
        ${m.ways.map(
          ([name, how], i) => `<dt>${name}</dt><dd>${i ? how : links(how, PRIVACY)}</dd>`
        )}
      </dl>

      <h2>${m.nextTitle}</h2>
      ${m.next.map((p) => `<p>${p}</p>`)}

      <h2>${m.othersTitle}</h2>
      <p>${m.others}</p>

      <p><a class="btn" href="${LANGS[lang]}#download">${t.compare.back}</a></p>
    </article>
  `;
  return layout({ t, lang, page: 'spotify/', title: m.title, description: m.description, body });
}
