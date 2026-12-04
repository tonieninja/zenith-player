import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }));
vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(async () => {}),
  emitTo: vi.fn(async () => {}),
  listen: vi.fn(async () => () => {}),
}));
const httpFetch = vi.fn();
vi.mock('@tauri-apps/plugin-http', () => ({ fetch: (...a: unknown[]) => httpFetch(...a) }));

import { ALL_OFF, getLyrics, type Track } from '../api/youtube';
import {
  getLyricsPrefs,
  lyricsUpgrade,
  moveSource,
  setLyricsPrefs,
  toggleSource,
} from '../lyrics/prefs';
import { localizeLyricsReason } from '../lyrics/reasons';

const track: Track = {
  id: 'autoRace1xxxxxxx',
  type: 'track',
  title: 'Get Lucky',
  artist: 'Daft Punk',
  cover: '',
};

const json = (body: unknown, status = 200) => ({
  ok: status >= 200 && status < 300,
  status,
  text: async () => JSON.stringify(body),
  headers: { get: () => null },
});

describe('Auto lyrics race', () => {
  it('does not flash Lyrics.ovh text before a verified LRCLib match', async () => {
    httpFetch.mockImplementation(async (url: string) => {
      const u = String(url);
      if (u.includes('api.lyrics.ovh')) {
        return json({ lyrics: 'One More Time\\nMusic is the key' });
      }
      if (u.includes('lrclib.net')) {
        await new Promise((r) => setTimeout(r, 40));
        return json([
          {
            trackName: 'Get Lucky',
            artistName: 'Daft Punk',
            duration: 369,
            syncedLyrics:
              '[00:00.00] Like the legend of the phoenix\\n[00:04.00] All ends with beginnings',
            plainLyrics: 'Like the legend of the phoenix',
          },
        ]);
      }
      if (u.includes('musixmatch') || u.includes('mxmcdn')) {
        await new Promise((r) => setTimeout(r, 80));
        return { ok: false, status: 503, text: async () => '', headers: { get: () => null } };
      }
      if (u.includes('genius.com')) {
        return { ok: false, status: 403, text: async () => '', headers: { get: () => null } };
      }
      if (u.includes('youtube.com') || u.includes('youtubekey') || u.includes('youtubei')) {
        return { ok: false, status: 404, text: async () => '', headers: { get: () => null } };
      }
      return { ok: false, status: 404, text: async () => '', headers: { get: () => null } };
    });

    const plains: Array<{ provider: string; text: string | null }> = [];
    const result = await getLyrics(track, 'en', 'Auto', (plain) => {
      plains.push({ provider: plain.provider, text: plain.text });
    });
    expect(plains.some((p) => p.provider === 'Lyrics.ovh')).toBe(false);
    expect(plains.some((p) => (p.text || '').includes('One More Time'))).toBe(false);
    expect(result?.provider).toBe('LRCLib');
    expect(result?.synced?.length).toBeGreaterThan(0);
  });
});

describe('Auto lyrics upgrades', () => {
  const LRC = '[00:00.00] Like the legend of the phoenix\n[00:04.00] All ends with beginnings';
  const miss = { ok: false, status: 404, text: async () => '', headers: { get: () => null } };
  const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
  const routes = (boiduMs: number) => {
    const urls: string[] = [];
    httpFetch.mockImplementation(async (url: string) => {
      const u = String(url);
      urls.push(u);
      if (u.includes('lrclib.net')) {
        await wait(40);
        return json([
          { trackName: 'Get Lucky', artistName: 'Daft Punk', duration: 369, syncedLyrics: LRC },
        ]);
      }
      if (u.includes('boidu.dev')) {
        await wait(boiduMs);
        return json({ syncedLyrics: LRC });
      }
      return miss;
    });
    return urls;
  };
  const song = (id: string): Track => ({ ...track, id, durationSec: 369 });
  const boiduFirst = () =>
    setLyricsPrefs({ order: moveSource(getLyricsPrefs(), 'Boidu', 0).order, off: [] });

  afterEach(() => {
    setLyricsPrefs(null);
    lyricsUpgrade.set(true);
  });

  it('shows LRCLib first and switches once to the top source when it arrives', async () => {
    routes(2000);
    boiduFirst();
    const seen: string[] = [];
    const res = await getLyrics(song('upgrade1xxxxxxx'), 'en', 'Auto', (r) => {
      if (r.synced?.length) seen.push(r.provider);
    });
    expect(seen).toEqual(['LRCLib', 'Boidu']);
    expect(res?.provider).toBe('Boidu');
    expect(res?.upgradedFrom).toBe('LRCLib');
  });

  it('never switches down to a lower-ranked source', async () => {
    routes(2000);
    const seen: string[] = [];
    const res = await getLyrics(song('upgrade2xxxxxxx'), 'en', 'Auto', (r) => {
      if (r.synced?.length) seen.push(r.provider);
    });
    expect(seen).toEqual(['LRCLib']);
    expect(res?.provider).toBe('LRCLib');
  });

  it('keeps today timing without a listener or with upgrades off', async () => {
    routes(2000);
    boiduFirst();
    expect((await getLyrics(song('upgrade3xxxxxxx'), 'en', 'Auto'))?.provider).toBe('LRCLib');
    lyricsUpgrade.set(false);
    const seen: string[] = [];
    const res = await getLyrics(song('upgrade4xxxxxxx'), 'en', 'Auto', (r) => {
      if (r.synced?.length) seen.push(r.provider);
    });
    expect(seen).toEqual([]);
    expect(res?.provider).toBe('LRCLib');
  });

  it('skips disabled sources and refetches when the sources change', async () => {
    const urls = routes(10);
    setLyricsPrefs(toggleSource(getLyricsPrefs(), 'Boidu', false));
    await getLyrics(song('upgrade5xxxxxxx'), 'en', 'Auto');
    expect(urls.some((u) => u.includes('boidu'))).toBe(false);
    setLyricsPrefs(null);
    await getLyrics(song('upgrade5xxxxxxx'), 'en', 'Auto');
    expect(urls.some((u) => u.includes('boidu'))).toBe(true);
  });

  it('asks nobody when every source is off', async () => {
    const urls = routes(10);
    const p = getLyricsPrefs();
    setLyricsPrefs({ order: p.order, off: [...p.order] });
    const res = await getLyrics(song('upgrade6xxxxxxx'), 'en', 'Auto');
    expect(urls).toEqual([]);
    expect(res?.failures?.[0]?.reason).toBe(ALL_OFF);
    expect(localizeLyricsReason(ALL_OFF, 'pl')).toContain('wyłączone');
  });
});

describe('LRCLib version picking', () => {
  const LRC = '[00:01.00] a made up first line\n[00:05.00] a made up second line';
  const club: Track = {
    ...track,
    title: 'Stay With Me (Club Mix)',
    artist: 'Miki Matsubara',
    durationSec: 343,
  };
  const serve = (pick: (u: string) => unknown[]) => {
    const urls: string[] = [];
    httpFetch.mockImplementation(async (url: string) => {
      const u = decodeURIComponent(String(url));
      urls.push(u);
      return json(u.includes('lrclib.net') ? pick(u) : []);
    });
    return urls;
  };

  it('takes synced lyrics of the right length over plain text with a closer title', async () => {
    serve(() => [
      {
        trackName: 'Stay With Me (Club Mix)',
        artistName: 'Miki Matsubara',
        duration: 343,
        plainLyrics: 'plain',
      },
      {
        trackName: 'Mayonaka no Door / Stay With Me (club mix)',
        artistName: 'Miki Matsubara',
        duration: 343,
        syncedLyrics: LRC,
      },
    ]);
    const res = await getLyrics({ ...club, id: 'lrcVersion1x' }, 'en', 'LRCLib');
    expect(res?.synced?.length).toBe(2);
  });

  it('keeps asking past plain text when only another cut has timings', async () => {
    const urls = serve((u) =>
      u.includes('q=')
        ? [
            {
              trackName: '真夜中のドア／Stay With Me',
              artistName: '松原みき',
              duration: 346,
              syncedLyrics: LRC,
            },
          ]
        : [
            {
              trackName: '真夜中のドア〜stay with me',
              artistName: 'Miki Matsubara',
              duration: 312,
              syncedLyrics: LRC,
              plainLyrics: 'plain',
            },
          ]
    );
    const song = {
      ...club,
      id: 'lrcVersion2x',
      title: '真夜中のドア〜stay with me',
      durationSec: 346,
    };
    const res = await getLyrics(song, 'en', 'LRCLib');
    expect(res?.synced?.length).toBe(2);
    expect(urls.filter((u) => u.includes('lrclib.net'))).toHaveLength(2);
  });

  it('keeps plain text of the right artist over timed lyrics of another song with the same title', async () => {
    serve((u) =>
      u.includes('artist_name=')
        ? [{ trackName: 'Stay', artistName: 'Zedd', duration: 210, plainLyrics: 'plain' }]
        : [{ trackName: 'Stay', artistName: 'Someone Else', duration: 211, syncedLyrics: LRC }]
    );
    const song = { ...track, id: 'lrcVersion4x', title: 'Stay', artist: 'Zedd', durationSec: 210 };
    const res = await getLyrics(song, 'en', 'LRCLib');
    expect(res?.synced).toBeUndefined();
    expect(res?.text).toBe('plain');
  });

  it('falls back to the title without the mix note and keeps plain text when nothing is timed', async () => {
    const urls = serve((u) =>
      u.includes('track_name=Stay With Me&')
        ? [
            {
              trackName: 'Stay With Me',
              artistName: 'Miki Matsubara',
              duration: 312,
              syncedLyrics: LRC,
              plainLyrics: 'plain',
            },
          ]
        : []
    );
    const res = await getLyrics({ ...club, id: 'lrcVersion3x' }, 'en', 'LRCLib');
    expect(res?.synced).toBeUndefined();
    expect(res?.text).toBe('plain');
    expect(urls.at(-1)).toContain('track_name=Stay With Me&artist_name=Miki Matsubara');
  });
});
