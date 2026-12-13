import { day, english, html, layout, links, megabytes, repo, ORIGIN, REPO } from './layout.mjs';

const LATEST = `href="${REPO}/releases/latest"`;
const ICON = `<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M10 2.5v10m0 0-4-4m4 4 4-4M3.5 15.5h13" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" /></svg>`;

/**
 * Tekst ludowy z XVIII wieku, w domenie publicznej; przy każdym słowie początek i długość w ćwierćnutach.
 * Linijka trwa 8 ćwierćnut, melodię do tych samych wartości gra main.js.
 */
const SONG = [
  [
    ['Frère', 0, 2],
    [' Jacques,', 2, 2],
    [' Frère', 4, 2],
    [' Jacques', 6, 2],
  ],
  [
    ['Dormez-', 0, 2],
    ['vous&nbsp;?', 2, 2],
    [' Dormez-', 4, 2],
    ['vous&nbsp;?', 6, 2],
  ],
  [
    ['Sonnez', 0, 1],
    [' les', 1, 0.5],
    [' matines&nbsp;!', 1.5, 2.5],
    [' Sonnez', 4, 1],
    [' les', 5, 0.5],
    [' matines&nbsp;!', 5.5, 2.5],
  ],
  [
    ['Ding,', 0, 1],
    [' dang,', 1, 1],
    [' dong.', 2, 2],
    [' Ding,', 4, 1],
    [' dang,', 5, 1],
    [' dong.', 6, 2],
  ],
];
const word = ([text, at, len]) => {
  const bare = text.trimStart();
  return `${text.length > bare.length ? ' ' : ''}<span class="w" data-at="${at}" data-len="${len}">${bare}</span>`;
};

// wers to dwa razy ta sama fraza, więc zawija się między nimi, a nie w środku
const phrases = (words) =>
  [words.filter(([, at]) => at < 4), words.filter(([, at]) => at >= 4)]
    .map((half) => `<span class="phrase">${half.map(word).join('').trim()}</span>`)
    .join(' ');

// [system, etykieta systemu, rodzaj, plik wydania, dopisek]; pusty system to dalszy plik tego samego
const FILES = (f) => {
  const kind = (text, arch) => text.replace('{arch}', arch);
  return [
    ['windows-x64', f.win, kind(f.installer, f.bit64), 'x64-setup.exe', f.installerNote],
    ['', '', kind(f.portable, f.bit64), 'x64_portable.exe', f.portableNote],
    ['windows-arm', f.winArm, kind(f.installer, 'ARM64'), 'arm64-setup.exe'],
    ['', '', kind(f.portable, 'ARM64'), 'arm64_portable.exe'],
    ['windows-x86', f.win32, kind(f.installer, f.bit32), 'x86-setup.exe'],
    ['', '', kind(f.portable, f.bit32), 'x86_portable.exe'],
    ['linux-deb', 'Debian, Ubuntu, Mint', '.deb', 'amd64.deb'],
    ['linux-rpm', 'Fedora, openSUSE', '.rpm', 'x86_64.rpm'],
    ['linux-appimage', f.anyLinux, 'AppImage', 'amd64.AppImage', f.appImageNote],
    ['linux-arm-deb', f.linuxArm, '.deb', '_arm64.deb'],
    ['linux-arm-rpm', '', '.rpm', 'aarch64.rpm'],
    ['linux-arm-appimage', '', 'AppImage', 'aarch64.AppImage'],
    ['mac', f.mac, f.dmg, 'universal.dmg', f.macNote],
  ];
};

const credit = ([label, text]) => `<dt>${label}</dt><dd>${text}</dd>`;

export function home({ t, lang, release, checked }) {
  const version = release.tag_name.replace(/^v/, '');
  const [win, kind, sys] = t.os['windows-x64'];
  const linux = [
    ['btn', '.deb', 'amd64.deb'],
    ['btn alt', '.rpm', 'x86_64.rpm'],
    ['btn alt', 'AppImage', 'amd64.AppImage'],
  ];
  const c = t.credits;

  const body = html`
    <section class="panel front" aria-labelledby="title">
      <h1 class="title" id="title">Zenith Player</h1>
      <p class="subtitle">${t.subtitle}</p>

      <div class="get">
        <div class="get-row">
          <a class="btn" ${LATEST} data-asset="x64-setup.exe">${ICON}<span>${win}</span></a>
        </div>
        <div class="get-row linux">
          ${linux.map(
            ([cls, name, asset]) =>
              `<a class="${cls}" ${LATEST} data-asset="${asset}">${ICON}<span>${name} · <span data-size="${asset}"></span></span></a>`
          )}
        </div>
        <p class="spec linux">
          v<span data-version></span> · <span class="arm">ARM64 · </span>${t.linuxSpec}
        </p>
        <p class="phone">${t.phone}</p>
        <button type="button" class="btn alt copy-link">${t.copyLink}</button>
        <p class="spec" data-get-spec>
          v<span data-version></span> · ${kind} · <span data-size="x64-setup.exe"></span> · ${sys}
        </p>
        <p class="trust" data-get-trust>${t.trust}</p>
        <p class="trust mac">${t.trustMac}</p>
        <p class="also">
          ${links(
            t.released.replace('{date}', day(lang, release.published_at)),
            repo(`/releases/tag/v${version}`) + english(lang)
          )}
          ${checked && `<br />${t.checked.replace('{date}', day(lang, checked))}`}
          <br />${links(t.also, 'href="#download"')}
        </p>
      </div>

      <dl class="numbers" aria-label="${t.numbersLabel}">
        ${t.numbers.map(([n, what]) => `<div><dt>${what}</dt><dd>${n}</dd></div>`)}
      </dl>

      <div class="demo">
        <ol class="lyrics" aria-label="${t.demoLabel}">
          ${SONG.map(
            (words, i) => `
              <li${i ? '' : ' class="now"'}>
                <button type="button" class="line">
                  <time>[00:00.00]</time>
                  <span class="sung" lang="fr">${phrases(words)}</span>
                  ${t.demoLines[i] ? `<small>${t.demoLines[i]}</small>` : ''}
                </button>
              </li>`
          )}
        </ol>
        <div class="demo-side">
          <button type="button" class="btn alt" data-demo hidden>${t.demoPlay}</button>
          <p class="note">${t.demoNote}</p>
        </div>
      </div>

      <figure class="photo">
        <video
          preload="none"
          muted
          loop
          playsinline
          width="1440"
          height="900"
          poster="/img/hero.jpg"
          aria-label="${t.videoLabel}"
        >
          <source src="/img/hero.av1.mp4" type='video/mp4; codecs="av01.0.08M.08"' />
          <source src="/img/hero.mp4" type="video/mp4" />
        </video>
        <figcaption>${links(t.videoCaption, 'href="https://ncs.io/onandon"')}</figcaption>
      </figure>
    </section>

    <section class="panel" id="tracks" aria-labelledby="tracks-h">
      <h2 id="tracks-h">${t.tracksTitle}</h2>
      <ol class="tracks">
        ${t.tracks.map(
          ([name, len, text]) =>
            `<li><h3>${name}</h3><span class="len">${len}</span><p>${text.replace('<a>', '<a href="spotify/">')}</p></li>`
        )}
      </ol>
    </section>

    <section class="panel" aria-labelledby="credits-h">
      <h2 id="credits-h">${t.creditsTitle}</h2>
      <div class="credits">
        <dl>
          ${credit(c.engine)} ${credit(c.window)} ${credit([c.lyrics, t.sourceNames])}
          ${credit(c.scrobbling)} ${credit([c.languages, Object.values(t.names).join(', ')])}
          ${credit(c.linux)}
          ${credit([c.author, '<a href="https://github.com/tonieninja">tonieninja</a>'])}
          ${credit([c.license[0], `AGPL-3.0-only, ${links(c.license[1], repo())}`])}
        </dl>
        <ul class="margin-notes">
          <li>
            <b>${t.ramTitle}</b>
            <table class="ram">
              <tbody>
                ${t.ramMb.map(
                  (mb, i) =>
                    `<tr style="--v: ${(mb / t.ramMb[0]).toFixed(2)}"><td>${t.ram[i]}</td><td>~${megabytes(lang, mb)}</td></tr>`
                )}
              </tbody>
            </table>
            <p class="note">${t.ramNote} <a href="compare/">${t.compareLink}</a></p>
          </li>
          <li><b>${t.helpersTitle}</b> ${t.helpers}</li>
        </ul>
      </div>
    </section>

    <section class="panel" id="download" aria-labelledby="download-h">
      <h2 id="download-h">${t.filesTitle}</h2>
      <table class="files">
        <thead>
          <tr>
            ${t.filesHead.map((h) => `<th scope="col">${h}</th>`)}
          </tr>
        </thead>
        <tbody>
          ${FILES(t.files).map(
            ([os, sysName, name, asset, note]) =>
              `<tr${os ? ` data-os="${os}"` : ''}><td>${sysName}</td><td><a ${LATEST} data-asset="${asset}">${name}</a>${note ? `<small>${note}</small>` : ''}</td><td><span data-size="${asset}"></span></td></tr>`
          )}
        </tbody>
      </table>

      <p class="cmd">
        <span>${t.scoop}</span>
        <code
          >scoop bucket add zenith https://github.com/<wbr />tonieninja/<wbr />scoop-zenith; scoop
          install zenith/zenith</code
        >
        <button class="copy" type="button" hidden>${t.copy}</button>
      </p>

      <div class="fine">
        <p>${links(t.fine[0], repo('/blob/main/CODE_SIGNING.md') + english(lang))}</p>
        <p>${t.fine[1]}</p>
        <p>
          ${links(
            t.fine[2],
            `${LATEST} data-asset="SHA256SUMS"`,
            repo('/blob/main/CHANGELOG.md') + english(lang)
          )}
        </p>
        <p>${t.fine[3]}</p>
      </div>
    </section>

    <section class="panel" aria-labelledby="liner-h">
      <h2 id="liner-h">${t.faqTitle}</h2>
      <div class="liner">
        ${t.faq.map(
          ([q, a]) =>
            `<section><h3>${q}</h3>${
              Array.isArray(a)
                ? `<ul>${a.map((x) => `<li>${x}</li>`).join('')}</ul>`
                : `<p>${a}</p>`
            }</section>`
        )}
      </div>
      <p>${links(t.faqMore, `href="/help/"${english(lang)}`)}</p>
    </section>

    <section class="panel" id="privacy" aria-labelledby="privacy-h">
      <h2 id="privacy-h">${t.privacyTitle}</h2>
      <div class="small">
        ${t.privacy.map((p) => `<p>${p}</p>`)}
        <p>${links(t.privacyFull, `href="/privacy/"${english(lang)}`)}</p>
      </div>
    </section>
    <script type="application/json" id="text">
      ${JSON.stringify({
        os: t.os,
        copied: t.copied,
        pause: t.pause,
        play: t.play,
        demoPlay: t.demoPlay,
        demoStop: t.demoStop,
      }).replaceAll('<', '\\u003c')}
    </script>
  `;

  const names = { name: 'Zenith Player', alternateName: ['Zenith', 'zenith-player'] };
  const schema = {
    '@context': 'https://schema.org',
    '@graph': [
      { '@type': 'WebSite', ...names, url: `${ORIGIN}/` },
      {
        '@type': 'SoftwareApplication',
        ...names,
        url: `${ORIGIN}/`,
        image: `${ORIGIN}/img/icon.png`,
        description: t.description,
        applicationCategory: 'MultimediaApplication',
        operatingSystem: 'Windows, Linux, macOS',
        softwareVersion: version,
        offers: { '@type': 'Offer', price: '0', priceCurrency: 'USD' },
        license: 'https://www.gnu.org/licenses/agpl-3.0.html',
        sameAs: [REPO],
      },
    ],
  };
  return layout({ t, lang, title: t.title, description: t.description, schema, os: true, body });
}
