import { day, ld, NAME, ORIGIN, REPO, subpage } from './layout.mjs';

const DIR = '/img/changelog/';
const img = (file, w, h, alt, first) =>
  `<img src="${file.includes('/') ? file : DIR + file}.webp" width="${w}" height="${h}" alt="${alt}"${first ? ' fetchpriority="high"' : ' loading="lazy"'} decoding="async">`;

const change = (heading, text, media, kind = '') =>
  `<section class="zmiana ${kind}"><div><h3>${heading}</h3>${text}</div><figure>${media}</figure></section>`;

const wave = (kind, loud) =>
  `<path class="${kind}" d="${Array.from({ length: 90 }, (_, i) => {
    const h = loud(i) * (26 + 22 * Math.abs(Math.sin(i * 2.7) * Math.cos(i * 1.3)));
    return h > 0.5 ? `M${i * 10 + 5} ${(50 - h).toFixed(1)}V${(50 + h).toFixed(1)}` : '';
  }).join('')}"/>`;
const ramp = (i, from, to) => Math.min(1, Math.max(0, (i - from) / (to - from)));
const row = (version, note, next) =>
  `<p><b>${version}</b> ${note}</p><svg viewBox="0 0 900 100" preserveAspectRatio="none" aria-hidden="true">${wave('stary', (i) => 1 - ramp(i, 40, 54))}${wave('nowy', next)}</svg>`;
const crossfade = `<div class="przejscie">${row('5.0.2', 'the old song ends, silence, the new one starts', (i) => (i > 62 ? 1 : 0))}${row('5.1.0', 'the new song comes in while the old one gets quiet', (i) => ramp(i, 38, 54))}</div>`;

export const RELEASES = [
  {
    version: '5.2.0',
    date: '2026-12-30',
    lead: 'Music videos up to 8K on Windows.',
    hero: ['video', 1920, 1080, 'A 4K video of the Sun from NASA playing in the whole Zenith window'],
    body: `<ul>
<li>music videos in 1080p, 1440p, 4K and 8K on Windows, decoded by the graphics card</li>
<li>1080p and 1440p fit in 60 MB, and before 4K or 8K Zenith tells you how much more they need</li>
<li>when the graphics card can't keep up, the video loads one step lower</li>
<li>a video no longer drops to 360p at random</li>
<li>jumping to the end of a video no longer takes the picture away</li>
</ul>`,
  },
  {
    version: '5.1.1',
    date: '2026-12-29',
    lead: 'A portable version you can put on a USB stick.',
    hero: ['portable', 1920, 1080, 'The Zenith window as a USB stick, with a metal plug on its side'],
    body: `<ul>
<li>the portable version keeps your settings, playlists, sign-in and downloads in a folder next to the .exe</li>
<li>music videos in 720p, if you turn it on in Settings</li>
<li>several servers of your own at once, and music you bought on Bandcamp</li>
<li>songs from your server download as the original file, FLAC included</li>
<li>long playlists no longer end early</li>
</ul>`,
  },
  {
    version: '5.1.0',
    date: '2026-12-29',
    lead: 'Four new styles, a crossfade that works and smoother scrolling.',
    hero: [
      'styles',
      1920,
      1080,
      'One window cut into four new styles: Clear Glass, Hi-Fi, Mochi and Blueprint',
    ],
    body: `${change(
      'Clear Glass is cut out of your wallpaper',
      '<p>On Windows it takes the picture from your desktop and bends it under the panels. The picture stays on your computer. macOS and Linux get a background of their own.</p>',
      img(
        'glass',
        1920,
        1200,
        'The player in Clear Glass, with the Sun from the wallpaper showing through'
      )
    )}
${change(
  'Hi-Fi, Mochi and Blueprint',
  '<p>In Hi-Fi the volume is a knob. Mochi has a face on the progress bar. Blueprint measures your covers. With these there are twelve styles, each in dark and light.</p>',
  [
    ['knob', 'The volume knob in Hi-Fi'],
    ['mochi', 'The progress bar with a face in Mochi'],
    ['blueprint', 'A cover with dimension lines in Blueprint'],
  ]
    .map(([file, alt]) => img(file, 640, 480, alt))
    .join(''),
  'trzy'
)}
${change(
  'Crossfade is rebuilt',
  '<p>In 5.0.2 it often didn’t start and left a second or more of silence. Now the next song comes in where the old one gets quiet, at the same loudness. An album played in order still has no gap.</p>',
  crossfade
)}
${change(
  'You decide how songs blend',
  '<p>From 1 to 15 seconds, with a blend style and a separate choice for skipping. It works with bit-perfect output too.</p>',
  img(
    'crossfade',
    620,
    730,
    'Crossfade settings in the Hi-Fi style: duration, blend style and what happens when you skip a song'
  ),
  'obok'
)}
${change(
  'Full screen fills the screen',
  '<p>F11 covers the Windows taskbar. The cover, title and lyrics grow with the screen, and the next song shows up in the last 20 seconds.</p>',
  img(
    'fullscreen',
    1920,
    1080,
    'Full screen with a large cover and lyrics over the colors of the cover'
  )
)}
${change(
  'Faster',
  '<p>Measured on one PC with a 200 Hz screen and a fast connection. A slower computer can still lose a frame. The MacBook row comes from <a href="https://github.com/tonieninja/zenith-player/issues/17">a user who measured both versions</a>. The Mac itself drew less that day too, so the player’s own share went from about 9 W to 3 W.</p>',
  `<table><thead><tr><th></th><th scope="col">5.0.2</th><th scope="col">5.1.0</th></tr></thead><tbody>
<tr><th scope="row">Lost frames, two minutes around the app</th><td>6</td><td>0</td></tr>
<tr><th scope="row">From <i>Next</i> to sound</th><td>0.2 to 0.5 s</td><td>0.01 s</td></tr>
<tr><th scope="row">Memory after 30 seconds of nothing</th><td>5 MB</td><td>2 MB</td></tr>
<tr><th scope="row">MacBook Pro M2 with live lyrics, whole computer</th><td>12 W</td><td>4.2 W</td></tr>
<tr><th scope="row">Installer, 64-bit Windows</th><td>29 MB</td><td>24 MB</td></tr></tbody></table>`,
  'obok'
)}
${change(
  'Covers of music videos are sharp',
  '<p>Zenith used to keep only 306 px of their height and stretch that. Left is before, right is now.</p>',
  img('covers', 1600, 900, 'One cover, blurry on the left half and sharp on the right'),
  'obok'
)}
${change(
  'Put a line on a card',
  '<p>Right-click the lyrics to copy a line or put it on a share card. Save it as a picture or a moving GIF.</p>',
  img('card', 808, 1000, 'A share card with a cover, a title and one line of lyrics'),
  'obok'
)}
${change(
  'A song keeps its own sound',
  '<p>Turn on <i>Only for this song</i> and the speed, key, reverb and effect come back every time it plays.</p>',
  img('effects', 760, 760, 'The effects panel in Blueprint, with Only for this song turned on'),
  'obok'
)}
${change(
  'Eight more languages',
  '<p>Czech, Danish, Finnish, Greek, Hungarian, Norwegian, Romanian and Swedish. That makes 28.</p>',
  img('languages-1', 1320, 860, 'The sidebar in Czech, Danish, Finnish and Greek') +
    img('languages-2', 1320, 860, 'The sidebar in Hungarian, Norwegian, Romanian and Swedish'),
  'dwa'
)}
${change(
  'Updates say what they bring',
  '<p>The window shows what changed and how much is left to download. <i>Later</i> leaves the music playing, and the new version installs when you close Zenith.</p>',
  img('update', 840, 920, 'The update window with the version number and a list of changes'),
  'obok'
)}
<h3>Also in 5.1.0</h3>
<ul>
<li>paste a song link from Apple Music, Deezer, TIDAL or Shazam in the search</li>
<li>YouTube streams that never end, like lofi radio, play</li>
<li><i>Undo</i> brings back a deleted playlist or a removed heart</li>
<li>playlists come over from Google Takeout</li>
<li>resizing the window no longer stutters</li>
<li>macOS: the system window buttons, rounded corners and a shadow</li>
</ul>
<p>Thanks to <a href="https://github.com/IgorRichard13">IgorRichard13</a> for the blurry covers and to <a href="https://github.com/aabdsal">aabdsal</a> for two detailed macOS reports.</p>`,
  },
  {
    version: '5.0.2',
    date: '2026-12-25',
    lead: 'Two windows without stutter.',
    body: change(
      'The mini player and the main window at once',
      '<p>With both open, each lost every second frame. Now each one follows the screen on its own. Playing with lyrics also takes about half the memory it did in 5.0.1.</p>',
      img('/img/layout/mini-card', 576, 576, 'The mini player as a card with a cover and buttons'),
      'obok'
    ),
  },
  {
    version: '5.0.1',
    date: '2026-12-24',
    lead: 'A small window next to the clock.',
    body: change(
      'The whole queue next to the clock',
      '<p>Click the icon to see what’s next, move in the song, shuffle or repeat. This release also brought Sped up, Vaporwave, 8D, Party next door, Old radio and Bass boosted.</p>',
      img(
        'tray',
        540,
        870,
        'The small window next to the clock with the playing song and the queue'
      ),
      'obok'
    ),
  },
  {
    version: '5.0.0',
    date: '2026-12-24',
    lead: 'Zenith written again from the start.',
    body: change(
      'A native window',
      '<p>The interface is no longer a web page. Memory went from 170 MB in 4.10.2 to about 30, and with 5.1.0 it’s about 9. Styles, six layouts of the player, moving from Spotify and lossless files from your own server came with it.</p>',
      img('/img/layout/cinema', 1280, 800, 'The Cinema layout: lyrics over a large blurred cover')
    ),
  },
];

export function changelog({ t }) {
  const [latest] = RELEASES;
  const release = ({ version, date, lead, hero, body }) =>
    `<article id="v${version}"><header><h2>${version}</h2><p><time datetime="${date}">${day('en', date)}</time>. ${lead}</p></header>${hero ? `<figure>${img(...hero, version === latest.version)}</figure>` : ''}
${body}
<p class="calosc"><a href="${REPO}/releases/tag/v${version}">Everything in ${version}</a></p></article>`;
  return subpage({
    t,
    lang: 'en',
    page: 'changelog/',
    langs: ['en'],
    heading: 'What’s new',
    title: `What’s new in ${NAME} ${latest.version}, in pictures`,
    description: `${NAME} ${latest.version}: ${latest.lead} Every release with pictures: styles, layouts, music videos, lyrics and the portable version.`,
    intro: `The changes you can see, release by release. The small fixes are in <a href="${REPO}/blob/main/CHANGELOG.md">the full list</a>.`,
    inside: 'nowosci',
    image: `${DIR}${latest.version}.jpg`,
    head: ld({
      '@type': 'Article',
      headline: `${NAME} ${latest.version}`,
      datePublished: latest.date,
      image: `${ORIGIN}${DIR}${latest.version}.jpg`,
      author: { '@type': 'Person', name: 'tonieninja', url: 'https://github.com/tonieninja' },
    }),
    content: RELEASES.map(release).join('\n'),
  });
}
