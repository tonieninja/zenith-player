import { describe, expect, it } from 'vitest';
import privacy from '../../PRIVACY.md?raw';

const code = import.meta.glob<string>(
  [
    '../**/*.{ts,tsx}',
    '!../__tests__/**',
    '!../**/*.test.*',
    '../../src-tauri/src/**/*.rs',
    '!../../src-tauri/src/**/tests.rs',
    '../../src-tauri/remote/*.html',
  ],
  { query: '?raw', import: 'default', eager: true }
);

// host (albo jego domena) i słowo, pod którym PRIVACY.md go opisuje; null to adres, z którym aplikacja się nie łączy
const HOSTS: [string, string | null][] = [
  ['youtube.com', 'YouTube Music'],
  ['youtu.be', 'YouTube Music'],
  ['ytimg.com', 'YouTube Music'],
  ['googleusercontent.com', 'YouTube Music'],
  ['google.com', 'Google'],
  ['translate.googleapis.com', 'Google Translate'],
  ['lrclib.net', 'LRCLib'],
  ['musixmatch.com', 'Musixmatch'],
  ['genius.com', 'Genius'],
  ['163.com', 'NetEase'],
  ['qq.com', 'QQ Music'],
  ['kugou.com', 'Kugou'],
  ['boidu.dev', 'Boidu'],
  ['binimum.org', 'LyricsPlus'],
  ['prjktla.my.id', 'LyricsPlus'],
  ['betterlyrics.org', 'Unison'],
  ['lyrics.ovh', 'lyrics.ovh'],
  ['github.com', 'GitHub'],
  ['githubusercontent.com', 'GitHub'],
  ['ntfy.sh', 'ntfy.sh'],
  ['zenithplayer.me', 'zenithplayer.me'],
  ['deezer.com', 'Deezer'],
  ['spotify.com', 'Spotify'],
  ['music.apple.com', 'Apple Music'],
  ['tidal.com', 'TIDAL'],
  ['last.fm', 'Last.fm'],
  ['audioscrobbler.com', 'Last.fm'],
  ['listenbrainz.org', 'ListenBrainz'],
  ['libre.fm', 'Libre.fm'],
  ['sponsor.ajay.app', 'SponsorBlock'],
  ['returnyoutubedislikeapi.com', 'Return YouTube Dislike'],
  ['ailist.flow-tube.org', 'ailist.flow-tube.org'],
  ['jsdelivr.net', 'jsDelivr'],
  ['nuget.org', 'NuGet'],
  ['huggingface.co', 'Hugging Face'],
  ['shazam.com', 'Shazam'],
  // ten komputer albo nazwa, która nigdy nie trafia do sieci
  ['127.0.0.1', null],
  ['localhost', null],
  ['zenith-pot.invalid', null],
  // przestrzenie nazw XML i DTD plist
  ['www.w3.org', null],
  ['purl.org', null],
  ['schemas.xmlsoap.org', null],
  ['www.apple.com', null],
  // linki otwierane w przeglądarce
  ['discord.com', null],
  ['discord.gg', null],
  ['songkick.com', null],
  ['souloverai.com', null],
  ['buymeacoffee.com', null],
  ['microsoft.com', null],
  ['aka.ms', null],
];

function rule(host: string) {
  return HOSTS.find(([h]) => host === h || host.endsWith(`.${h}`));
}

describe('privacy policy', () => {
  it('names every service the code talks to', () => {
    expect(Object.keys(code).some((f) => f.endsWith('.rs'))).toBe(true);
    const unknown = new Set<string>();
    const missing = new Set<string>();
    for (const [file, raw] of Object.entries(code)) {
      // testy Rusta siedzą w tym samym pliku pod #[cfg(test)] i mają przykładowe adresy
      const src = file.endsWith('.rs') ? raw.split('#[cfg(test)]')[0] : raw;
      for (const m of src.matchAll(
        /(?:https?|wss?):\/\/([a-z0-9.-]+\.[a-z]{2,}|localhost|127\.0\.0\.1)/gi
      )) {
        const host = m[1].toLowerCase();
        const r = rule(host);
        if (!r) unknown.add(`${host} (${file})`);
        else if (r[1] && !privacy.includes(r[1])) missing.add(`${r[1]} for ${host}`);
      }
    }
    expect([...unknown]).toEqual([]);
    expect([...missing]).toEqual([]);
  });
});
