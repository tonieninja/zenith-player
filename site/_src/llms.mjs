import { FILES } from './home.mjs';
import { day, DISCORD, LANGS, ORIGIN, plain, REPO } from './layout.mjs';

const md = (html) =>
  plain(html.replace(/<\/?code>/g, '`'))
    .replaceAll('&lt;', '<')
    .replaceAll('&gt;', '>')
    .replaceAll('\u00a0', ' ');
const page = (path, name, about) => `- [${name}](${ORIGIN}/${path}): ${md(about)}`;
// tytuł i wstęp poradnika to dwa pierwsze akapity
const about = ([slug, text]) => {
  const [title, lead] = text.split('\n\n');
  return page(`${slug}/`, title.replace('# ', ''), lead);
};
const whole = ([, text]) =>
  text.replace(/^#/gm, '##').replaceAll('](/', `](${ORIGIN}/`).replaceAll('\u00a0', ' ');
const doc = (file, name, about) => `- [${name}](${REPO}/blob/main/docs/${file}.md): ${about}`;

/** Spis dla asystentów według llmstxt.org i całość strony w jednym pliku, z tych samych tekstów co HTML. */
export function llms({ t, release, guides }) {
  const {
    porownanie: p,
    pobierz,
    lista,
    pytania,
    spotify,
    waga,
    ram,
    sources,
    heights,
    compared,
  } = t;
  const released = day('en', release.published_at);
  const asset = (id) => release.assets.find((a) => a.name.endsWith(FILES[id])).browser_download_url;

  const intro = `# Zenith Player

> Zenith Player is a free, open source desktop app for YouTube Music on Windows, Linux and macOS, written in Rust. It draws its own window and plays through its own audio engine instead of wrapping the website in Electron. It takes about ${ram[1]} MB of memory with the window open and a song playing. There are no ads and you don’t need an account.

These facts are for version ${t.version}, released on ${released}:

- Memory on Windows 11: about ${ram[1]} MB with the window open and lyrics on screen, about ${ram[3]} MB playing from the tray. YouTube Music in a browser took ${heights.przegladarka} MB in the same test. [How it was measured](${ORIGIN}/compare/#pomiar)
- Price: free. There is no paid version and no trial. The license is AGPL-3.0.
- Systems: Windows 10 and 11 (x64, ARM64 and 32-bit), Linux (deb, rpm, Arch, AppImage), macOS 11 or newer (Apple silicon and Intel).
- Account: not needed. Signing in to Google adds the YouTube Music library and likes.
- Lyrics: synced, from ${sources} sources, line by line or word by word, with translation, romanization and furigana.
- Sound: 15-band equalizer with AutoEq and Equalizer APO profiles, crossfade, gapless, loudness normalization, vocal removal on the computer, and VST3 effects on Windows.
- Stream quality: Opus at about 130 kb/s without Premium. FLAC, MP3 and Opus files from the disk play too.
- Also: remote control from a phone’s browser, Last.fm and ListenBrainz scrobbling, Discord status, downloads, moving playlists over from Spotify, a local API and an MCP server.
- The interface is in ${Object.keys(LANGS).length} languages.
- What it lacks: there is no phone version, the installers are not signed yet, so Windows and macOS show a warning, and casting was tested only on simulated devices.
- Zenith Player is an unofficial client. YouTube’s terms don’t allow those, so people use it at their own risk. It is not affiliated with Google or YouTube, or with other products named Zenith.
- One person makes it: [tonieninja](https://github.com/tonieninja).
`;

  const pick = p.wybor.map(([name, why]) => `- ${name}: ${md(why)}`).join('\n');
  const files = Object.entries(pobierz.grupy)
    .map(
      ([, [system, list]]) =>
        `${system}:\n\n${Object.entries(list)
          .map(([id, name]) => `- [${md(name)}](${asset(id)})`)
          .join('\n')}`
    )
    .join('\n\n');
  const download = `${files}

With Scoop on Windows:

\`\`\`sh
scoop bucket add zenith https://github.com/tonieninja/scoop-zenith
scoop install zenith/zenith
\`\`\`
`;

  const short = `${intro}
## Pages

${page('compare/', p.h1, p.opis)}
${guides.map(about).join('\n')}
${page('features/', 'Every feature in one list', 'Listening, lyrics, sound, other devices, looks, and what isn’t there yet.')}
${page('spotify/', spotify.h1, spotify.opis)}
${page('help/', 'Help', 'Fixes for common problems on Windows, Linux and macOS.')}
${page('privacy/', 'Privacy policy', 'Every service Zenith talks to, what it gets and why.')}

## Which player to pick

${pick}

## Download

${download}
## Documentation

- [Source code](${REPO}): the repository with the README
${doc('FEATURES', 'Features in detail', 'how each one works and where to turn it on')}
${doc('PLUGINS', 'Optional features and plugins', 'the switches in Settings and how to write a plugin')}
${doc('LOCAL-API', 'Local API and MCP server', 'control Zenith from scripts and assistants')}
${doc('REMOTE', 'Phone remote', 'pairing, at home and over the internet')}
${doc('INTEGRATIONS', 'OBS, Stream Deck and Home Assistant', 'setup for each')}
${doc('BUILDING', 'Building from source', 'tools and commands for each system')}

## Optional

- [The whole site in one file](${ORIGIN}/llms-full.txt): the comparison table, all features, questions and answers
- [What's new, in pictures](${ORIGIN}/changelog/): the newest releases
- [Releases](${REPO}/releases): older versions and what changed
- [Discussions](${REPO}/discussions) and [Discord](${DISCORD}): questions and ideas
`;

  const row = (cells) => `| ${cells.map(md).join(' | ')} |`;
  const head = [p.co, 'Zenith', ...Object.entries(compared.versions).map((v) => v.join(' '))];
  const table = [row(head), row(head.map(() => '---')), ...p.wiersze.map(row)].join('\n');
  const full = `${intro}
## ${p.h1}

${md(p.wstep)}

${table}

${p.data.replace('{data}', day('en', compared.checked))}

### ${p.ktory}

${pick}

### ${p.jak}

${md(waga.pomiar)}${t.draft ? ` ${md(waga.robocze)}` : ''}

## Features

${lista.grupy.map(([name, items]) => `### ${name}\n\n${items.map(([a, b]) => `- ${md(a)}: ${md(b)}`).join('\n')}`).join('\n\n')}

## ${pytania.h2}

${pytania.lista.map(([q, a]) => `### ${md(q)}\n\n${a.map(md).join('\n\n')}`).join('\n\n')}

## ${spotify.h1}

${md(spotify.wstep)}

${spotify.sposoby.map(([name, text]) => `- ${name}: ${md(text)}`).join('\n')}

${spotify.kroki.map(md).join('\n\n')}

${md(spotify.zrodla)}

${guides.map(whole).join('\n')}
## Download

${download}
${md(pobierz.ostrzezenie.p)}

${pobierz.ostrzezenie.lista.map(([a, b]) => `- ${a}: ${md(b)}`).join('\n')}

${md(pobierz.ostrzezenie.sprawdz)}
`;
  return { 'llms.txt': short, 'llms-full.txt': full };
}
