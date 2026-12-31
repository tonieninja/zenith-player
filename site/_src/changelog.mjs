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
    version: '5.2.1',
    date: '2026-12-31',
    lead: 'Dropped frames, video formats and the portable version.',
    hero: ['sun', 1920, 1080, 'The Sun rising and setting in one even arc over the Zenith window'],
    body: `<ul>
<li>fixed dropped frames when you click around, scroll or change the theme</li>
<li>light themes are faster</li>
<li>Windows: music videos load in a format your graphics card can decode</li>
<li>portable: leftovers in Windows are removed on quit</li>
<li>Windows 11: full screen has no rounded corners and no thin border around it</li>
<li>fixed a crash with automatic downloads</li>
<li>Linux on Wayland: fixed a freeze after start</li>
</ul>`,
  },
  {
    version: '5.2.0',
    date: '2026-12-30',
    lead: 'Music videos up to 8K on Windows.',
    hero: [
      'video',
      1920,
      1080,
      'A 4K video of the Sun from NASA playing in the whole Zenith window',
    ],
    body: `<ul>
<li>music videos in 1080p, 1440p, 4K and 8K on Windows, decoded by the graphics card</li>
<li>1080p and 1440p stay under 60 MB of memory. 4K and 8K need more, Zenith tells you how much first</li>
<li>one step lower quality if the graphics card can't keep up</li>
<li>fixed: random drops to 360p, picture gone after jumping to the end of a video</li>
</ul>`,
  },
  {
    version: '5.1.1',
    date: '2026-12-29',
    lead: 'Portable version with its own data folder, 720p videos.',
    hero: [
      'portable',
      1920,
      1080,
      'The Zenith window as a USB stick, with a metal plug on its side',
    ],
    body: `<ul>
<li>portable: settings, playlists, sign-in and downloads are in a folder next to the .exe</li>
<li>music videos in 720p, turn it on in Settings</li>
<li>several of your own servers at once, Bandcamp purchases</li>
<li>songs from your server download as the original file, FLAC included</li>
<li>long playlists no longer end early</li>
</ul>`,
  },
  {
    version: '5.1.0',
    date: '2026-12-29',
    lead: 'Four new styles, rebuilt crossfade, smoother scrolling.',
    hero: [
      'styles',
      1920,
      1080,
      'One window cut into four new styles: Clear Glass, Hi-Fi, Mochi and Blueprint',
    ],
    body: `${change(
      'Clear Glass style',
      '<p>On Windows it uses your wallpaper as the background, bent under the panels. The picture stays on your computer. macOS and Linux have a built-in background.</p>',
      img(
        'glass',
        1920,
        1200,
        'The player in Clear Glass, with the Sun from the wallpaper showing through'
      )
    )}
${change(
  'Hi-Fi, Mochi and Blueprint',
  '<p>Hi-Fi has a volume knob, Mochi a face on the progress bar, Blueprint dimension lines on covers. 12 styles now, dark and light.</p>',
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
  'Rebuilt crossfade',
  '<p>In 5.0.2 it often didn’t start and left a second or more of silence. Now it starts where the old song gets quiet and matches the loudness. Albums played in order are still gapless.</p>',
  crossfade
)}
${change(
  'Crossfade settings',
  '<p>1 to 15 seconds, blend style, separate setting for skips. Works with bit-perfect output.</p>',
  img(
    'crossfade',
    620,
    730,
    'Crossfade settings in the Hi-Fi style: duration, blend style and what happens when you skip a song'
  ),
  'obok'
)}
${change(
  'Full screen',
  '<p>F11 now covers the Windows taskbar. Cover, title and lyrics scale with the screen. The next song shows up in the last 20 seconds.</p>',
  img(
    'fullscreen',
    1920,
    1080,
    'Full screen with a large cover and lyrics over the colors of the cover'
  )
)}
${change(
  'Performance',
  '<p>Measured on one PC with a 200 Hz screen and a fast connection, slower computers can still lose frames. The MacBook row is from <a href="https://github.com/tonieninja/zenith-player/issues/17">a user who measured both versions</a>. The Mac itself drew less that day too, the player alone went from about 9 W to 3 W.</p>',
  `<table><thead><tr><th></th><th scope="col">5.0.2</th><th scope="col">5.1.0</th></tr></thead><tbody>
<tr><th scope="row">From <i>Next</i> to sound</th><td>0.2 to 0.5 s</td><td>0.01 s</td></tr>
<tr><th scope="row">Memory after 30 seconds idle</th><td>5 MB</td><td>2 MB</td></tr>
<tr><th scope="row">MacBook Pro M2 with live lyrics, whole computer</th><td>12 W</td><td>4.2 W</td></tr>
<tr><th scope="row">Installer, 64-bit Windows</th><td>29 MB</td><td>24 MB</td></tr></tbody></table>`,
  'obok'
)}
${change(
  'Sharp covers for music videos',
  '<p>Only 306 px of their height was kept before. Left: 5.0.2, right: 5.1.0.</p>',
  img('covers', 1600, 900, 'One cover, blurry on the left half and sharp on the right'),
  'obok'
)}
${change(
  'Lyrics on share cards',
  '<p>Right-click a line to copy it or make a share card, PNG or GIF.</p>',
  img('card', 808, 1000, 'A share card with a cover, a title and one line of lyrics'),
  'obok'
)}
${change(
  'Effects per song',
  '<p><i>Only for this song</i> remembers speed, key, reverb and effect for that song.</p>',
  img('effects', 760, 760, 'The effects panel in Blueprint, with Only for this song turned on'),
  'obok'
)}
${change(
  'Eight more languages',
  '<p>Czech, Danish, Finnish, Greek, Hungarian, Norwegian, Romanian, Swedish. 28 in total.</p>',
  img('languages-1', 1320, 860, 'The sidebar in Czech, Danish, Finnish and Greek') +
    img('languages-2', 1320, 860, 'The sidebar in Hungarian, Norwegian, Romanian and Swedish'),
  'dwa'
)}
${change(
  'Update window',
  '<p>Shows the changes and the download progress. With <i>Later</i> the update installs when you close Zenith.</p>',
  img('update', 840, 920, 'The update window with the version number and a list of changes'),
  'obok'
)}
<h3>Also in 5.1.0</h3>
<ul>
<li>paste a song link from Apple Music, Deezer, TIDAL or Shazam in the search</li>
<li>YouTube livestreams like lofi radio</li>
<li><i>Undo</i> for deleted playlists and removed hearts</li>
<li>playlist import from Google Takeout</li>
<li>resizing the window no longer stutters</li>
<li>macOS: system window buttons, rounded corners, shadow</li>
</ul>
<p>Thanks to <a href="https://github.com/IgorRichard13">IgorRichard13</a> for the blurry covers and to <a href="https://github.com/aabdsal">aabdsal</a> for two detailed macOS reports.</p>`,
  },
  {
    version: '5.0.2',
    date: '2026-12-25',
    lead: 'Less memory, no stutter with two windows open.',
    body: change(
      'Mini player next to the main window',
      '<p>With both open, each lost every second frame. Fixed. Playing with lyrics takes about half the memory it did in 5.0.1.</p>',
      img('/img/layout/mini-card', 576, 576, 'The mini player as a card with a cover and buttons'),
      'obok'
    ),
  },
  {
    version: '5.0.1',
    date: '2026-12-24',
    lead: 'Tray window with the queue, sound presets.',
    body: change(
      'Tray window',
      '<p>Click the tray icon for the queue, seek bar, shuffle and repeat. New sound presets: Sped up, Vaporwave, 8D, Party next door, Old radio, Bass boosted.</p>',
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
    lead: 'New native interface.',
    body: change(
      'Native window',
      '<p>The interface is no longer a web page. Memory: 170 MB in 4.10.2, about 30 in 5.0.0, about 9 since 5.1.0. Also new: styles, six player layouts, Spotify import, lossless files from your own server.</p>',
      img('/img/layout/cinema', 1280, 800, 'The Cinema layout: lyrics over a large blurred cover')
    ),
  },
];

export function changelog({ t }) {
  const [latest] = RELEASES;
  const release = ({ version, date, lead, hero, body }) =>
    `<article id="v${version}"><header><h2>${version}</h2><p><time datetime="${date}">${day('en', date)}</time>. ${lead}</p></header>${hero ? `<figure>${img(...hero, version === latest.version)}</figure>` : ''}
${body}
<p class="calosc"><a href="${REPO}/releases/tag/v${version}">Full list for ${version}</a></p></article>`;
  return subpage({
    t,
    lang: 'en',
    page: 'changelog/',
    langs: ['en'],
    heading: 'Changelog',
    title: `Changelog | ${NAME} ${latest.version}`,
    description: `${NAME} ${latest.version}: ${latest.lead} Changes in every 5.x release, with screenshots.`,
    intro: `Main changes with screenshots. All of them, small fixes included, are in <a href="${REPO}/blob/main/CHANGELOG.md">CHANGELOG.md</a>.`,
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
