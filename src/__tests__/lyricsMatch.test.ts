import { describe, expect, it } from 'vitest';
import {
  captionsMatchLyrics,
  isAcceptableLyricsMatch,
  lyricsTitleVariants,
  pickBestSyncedLyrics,
  syncAgrees,
  syncAlignment,
  scoreLyricsMatch,
  shouldShowEarlyPlain,
  syncedDurationFits,
  titleSimilarity,
} from '../lyrics/match';
import {
  collectMusixmatchBundleUrls,
  extractMusixmatchSecretFromJs,
  geniusHttpError,
  MXM_SECRET_MISSING,
} from '../lyrics/providers';
import { localizeLyricsReason } from '../lyrics/reasons';

const lucky = { title: 'Get Lucky', artist: 'Daft Punk' };
const around = { title: 'Around the World', artist: 'Daft Punk' };

describe('lyrics title/artist/duration matching', () => {
  it('rejects Get Lucky matched to NOKIA', () => {
    const cand = { title: 'NOKIA', artist: 'Drake' };
    expect(isAcceptableLyricsMatch(lucky, cand)).toBe(false);
    expect(scoreLyricsMatch(lucky, cand)).toBeLessThan(8);
  });

  it('rejects another song by the same artist (One More Time)', () => {
    expect(isAcceptableLyricsMatch(lucky, { title: 'One More Time', artist: 'Daft Punk' })).toBe(
      false
    );
  });

  it('rejects a same-title song by a different artist (no duration)', () => {
    expect(
      isAcceptableLyricsMatch(around, { title: 'Around the World', artist: 'Aqua Timez' })
    ).toBe(false);
  });

  it('accepts the real Get Lucky / Daft Punk match', () => {
    expect(isAcceptableLyricsMatch(lucky, { title: 'Get Lucky', artist: 'Daft Punk' })).toBe(true);
    expect(
      isAcceptableLyricsMatch(lucky, {
        title: 'Get Lucky (feat. Pharrell Williams)',
        artist: 'Daft Punk',
      })
    ).toBe(true);
  });

  it('matches titles and artists outside the Latin alphabet', () => {
    const yoru = { title: '夜に駆ける', artist: 'YOASOBI', durationSec: 261 };
    expect(isAcceptableLyricsMatch(yoru, { ...yoru, durationSec: 262 })).toBe(true);
    expect(
      isAcceptableLyricsMatch(yoru, { title: '群青', artist: 'YOASOBI', durationSec: 248 })
    ).toBe(false);
    const kukla = { title: 'Кукла колдуна', artist: 'Король и Шут' };
    expect(isAcceptableLyricsMatch(kukla, kukla)).toBe(true);
  });

  it('keeps synced lyrics to the same cut', () => {
    expect(syncedDurationFits(199, 362)).toBe(false);
    expect(syncedDurationFits(128, 170)).toBe(false);
    expect(syncedDurationFits(200, 208)).toBe(true);
    expect(syncedDurationFits(600, 614)).toBe(true);
    expect(syncedDurationFits(undefined, 300)).toBe(true);
  });

  it('takes video captions as lyrics only when they agree with the lyrics tab', () => {
    const tab = '밤양갱\n달디달고 달디달고 달디단 밤양갱\n내가 먹고 싶었던 건';
    const own = [{ text: '달디달고 달디달고' }, { text: '달디단 밤양갱' }, { text: '(oh)' }];
    const english = [{ text: 'Sweet, so sweet' }, { text: 'Sweet chestnut jelly' }];
    expect(captionsMatchLyrics(own, tab)).toBe(true);
    expect(captionsMatchLyrics(english, tab)).toBe(false);
    expect(captionsMatchLyrics([], tab)).toBe(false);
  });

  it('uses duration to accept an exact title when the artist string is missing', () => {
    expect(
      isAcceptableLyricsMatch(
        { title: 'Around the World', artist: 'Daft Punk', durationSec: 429 },
        { title: 'Around the World', artist: '', durationSec: 430 }
      )
    ).toBe(true);
  });

  it('tries the title without the mix note and each name around 〜, ~, / or a dash', () => {
    expect(lyricsTitleVariants('Stay With Me (Club Mix)')).toEqual(['Stay With Me']);
    expect(lyricsTitleVariants('真夜中のドア〜stay with me')).toEqual([
      '真夜中のドア',
      'stay with me',
    ]);
    expect(lyricsTitleVariants('Mayonaka no Door / Stay With Me - Club Mix')).toEqual([
      'Mayonaka no Door',
      'Stay With Me',
    ]);
    expect(lyricsTitleVariants('Some Song - Remastered 2011')).toEqual(['Some Song']);
    expect(lyricsTitleVariants('Get Lucky')).toEqual([]);
  });

  it('matches one name of a two-name title, but not a shared version note', () => {
    const club = 'Mayonaka no Door / Stay With Me (club mix)';
    expect(titleSimilarity('Stay With Me (Club Mix)', club)).toBe(7);
    expect(titleSimilarity('真夜中のドア〜stay with me', 'Mayonaka no Door~stay with me')).toBe(7);
    expect(
      titleSimilarity('First Song - Remastered 2011', 'Other Tune - Remastered 2011')
    ).toBeLessThan(7);
    const wall = 'Another Brick in the Wall';
    expect(titleSimilarity(`${wall} - Part 2`, `${wall} - Part 1`)).toBeLessThan(7);
    expect(titleSimilarity('Hold On', 'Hold On - Reprise')).toBeLessThan(7);
  });

  it('trusts title and length when the artist is written in another script', () => {
    const q = { title: 'Stay With Me (Club Mix)', artist: 'Miki Matsubara', durationSec: 346 };
    const cand = { title: 'Mayonaka no Door / Stay With Me (club mix)', artist: '松原みき' };
    expect(isAcceptableLyricsMatch(q, { ...cand, durationSec: 346 })).toBe(true);
    expect(isAcceptableLyricsMatch(q, { ...cand, durationSec: 312 })).toBe(false);
  });

  it('accepts a radio-edit vs album duration gap when title and artist match', () => {
    expect(
      isAcceptableLyricsMatch(
        { title: 'Get Lucky (Radio Edit)', artist: 'Daft Punk', durationSec: 248 },
        { title: 'Get Lucky', artist: 'Daft Punk', durationSec: 369 }
      )
    ).toBe(true);
  });

  it('rejects a large duration mismatch even with the same title', () => {
    expect(
      isAcceptableLyricsMatch(
        { title: 'Around the World', artist: 'Daft Punk', durationSec: 429 },
        { title: 'Around the World', artist: 'Cover Band', durationSec: 180 }
      )
    ).toBe(false);
  });

  it('treats Polish diacritics as the same letters when scoring', () => {
    expect(
      isAcceptableLyricsMatch(
        { title: 'Wehikuł czasu', artist: 'Dżem' },
        { title: 'Wehikul czasu', artist: 'Dzem' }
      )
    ).toBe(true);
    expect(
      scoreLyricsMatch(
        { title: 'Wehikuł czasu', artist: 'Dżem' },
        { title: 'Wehikul czasu', artist: 'Dzem' }
      )
    ).toBeGreaterThanOrEqual(15);
  });

  it('rejects a Get Lucky hit whose duration is NOKIA-length', () => {
    expect(
      isAcceptableLyricsMatch(
        { title: 'Get Lucky', artist: 'Daft Punk', durationSec: 248 },
        { title: 'Get Lucky', artist: 'Daft Punk', durationSec: 221 }
      )
    ).toBe(true);
    expect(
      isAcceptableLyricsMatch(
        { title: 'Get Lucky', artist: 'Daft Punk', durationSec: 369 },
        { title: 'Get Lucky', artist: 'Daft Punk', durationSec: 221 }
      )
    ).toBe(false);
  });
});

describe('Auto lyrics display rules', () => {
  const song = (shift = 0, words = ['first line here', 'second line here', 'third line here']) =>
    words.map((text, i) => ({ time: 10 + i * 4 + shift, text }));

  it('prefers the higher-ranked source when votes and scores tie', () => {
    const lrclib = { provider: 'LRCLib', matchScore: 15, synced: song() };
    const mxm = { provider: 'Musixmatch', matchScore: 13, synced: song(0.1) };
    const order = ['Musixmatch', 'LRCLib'];
    expect(pickBestSyncedLyrics([lrclib, mxm], (p) => order.indexOf(p))?.provider).toBe(
      'Musixmatch'
    );
    expect(pickBestSyncedLyrics([lrclib, mxm], (p) => -order.indexOf(p))?.provider).toBe('LRCLib');
  });

  it('lets a clearly better match or more agreeing sources beat the top source', () => {
    const order = ['Musixmatch', 'LRCLib', 'Boidu'];
    const rank = (p: string) => order.indexOf(p);
    const lrclib = { provider: 'LRCLib', matchScore: 15, synced: song() };
    const wrongCut = { provider: 'Musixmatch', matchScore: 11, synced: song(0.1) };
    expect(pickBestSyncedLyrics([wrongCut, lrclib], rank)?.provider).toBe('LRCLib');
    const lonely = {
      provider: 'Musixmatch',
      matchScore: 15,
      synced: song(0, ['a b', 'c d', 'e f']),
    };
    const boidu = { provider: 'Boidu', synced: song(0.2) };
    expect(pickBestSyncedLyrics([lonely, lrclib, boidu], rank)?.provider).toBe('LRCLib');
  });

  it('drops the source the others disagree with, by timing or by text', () => {
    const late = { provider: 'LRCLib', matchScore: 15, synced: song(3) };
    const romaji = {
      provider: 'LRCLib',
      matchScore: 15,
      synced: song(0, ['yume naraba', 'dore hodo', 'yokatta deshou']),
    };
    const mxm = { provider: 'Musixmatch', matchScore: 15, synced: song(0.2) };
    const boidu = { provider: 'Boidu', synced: song() };
    expect(pickBestSyncedLyrics([late, mxm, boidu])?.provider).toBe('Musixmatch');
    expect(pickBestSyncedLyrics([romaji, mxm, boidu])?.provider).toBe('Musixmatch');
  });

  it('lines up a merged line with its split halves', () => {
    const merged = [
      { time: 1, text: '強くなれる理由を知った 僕を連れて進め' },
      { time: 18.8, text: '泥だらけの走馬灯に酔う こわばる心' },
    ];
    const split = [
      { time: 1, text: '強くなれる理由を知った' },
      { time: 7.5, text: '僕を連れて進め' },
      { time: 18.9, text: '泥だらけの走馬灯に酔う' },
      { time: 24.4, text: 'こわばる心' },
    ];
    expect(syncAlignment(merged, split)).toEqual({ shared: 1, close: 1 });
  });

  it('catches a version that drifts even when the middle of the song lines up', () => {
    const base = Array.from({ length: 20 }, (_, i) => ({
      time: 10 + i * 8,
      text: `line number ${i} here`,
    }));
    const drift = base.map((l, i) => ({ ...l, time: l.time + (i - 10) * 0.25 }));
    expect(syncAgrees(base, drift)).toBe(false);
    expect(
      syncAgrees(
        base,
        base.map((l) => ({ ...l, time: l.time + 0.4 }))
      )
    ).toBe(true);
  });

  it('does not early-show Lyrics.ovh plain text', () => {
    expect(
      shouldShowEarlyPlain({ provider: 'Lyrics.ovh', text: 'wrong song lyrics', matchScore: 0 })
    ).toBe(false);
  });

  it('allows verified plain text and YouTube Music', () => {
    expect(
      shouldShowEarlyPlain({
        provider: 'Musixmatch',
        text: 'like the legend of the phoenix',
        matchScore: 15,
      })
    ).toBe(true);
    expect(shouldShowEarlyPlain({ provider: 'YouTube Music', text: 'around the world' })).toBe(
      true
    );
  });
});

describe('Musixmatch secret extraction and Genius 403', () => {
  it('finds hashed turbopack chunks instead of only pages/_app', () => {
    const html = `
      <script src="https://s.mxmcdn.net/mxm-com/prod/1.43.0/_next/static/chunks/0a3swv2oz8k_v.js"></script>
      <script src="/_next/static/chunks/pages/_app-legacy.js"></script>
      <script src="https://s.mxmcdn.net/mxm-com/prod/1.43.0/_next/static/chunks/turbopack-x.js"></script>
    `;
    const urls = collectMusixmatchBundleUrls(html);
    expect(urls[0]).toContain('pages/_app-legacy.js');
    expect(urls.some((u) => u.includes('0a3swv2oz8k_v.js'))).toBe(true);
    expect(urls.findIndex((u) => u.includes('0a3swv2oz8k_v'))).toBeLessThan(
      urls.findIndex((u) => u.includes('turbopack'))
    );
  });

  it('decodes the reversed-base64 from() secret used by the community API', () => {
    const secret = 'community-secret';
    const payload = btoa(secret).split('').reverse().join('');
    const js = `const x = from("${payload}".split("").reverse().join(""));`;
    expect(extractMusixmatchSecretFromJs(js)).toBe(secret);
    expect(extractMusixmatchSecretFromJs('no secret here')).toBeNull();
    const bufferJs = `u=i.Buffer.from("${payload}".split("").reverse().join(""),"base64").toString()`;
    expect(extractMusixmatchSecretFromJs(bufferJs)).toBe(secret);
  });

  it('explains Genius 403 and a missing Musixmatch signature in both languages', () => {
    const g = geniusHttpError(403, 'search');
    expect(g).toMatch(/HTTP 403/);
    expect(g).toMatch(/another lyrics provider/);
    expect(localizeLyricsReason(g, 'en')).toMatch(/403/);
    expect(localizeLyricsReason(g, 'pl')).toMatch(/403/);
    expect(localizeLyricsReason(MXM_SECRET_MISSING, 'pl')).toMatch(/Musixmatch/);
    expect(localizeLyricsReason('Musixmatch timed out after 22s', 'en')).toBe(
      'Timed out after 22 s'
    );
    expect(localizeLyricsReason('Musixmatch timed out after 8s', 'pl')).toMatch(/8/);

    expect(
      localizeLyricsReason('Signature secret not found in Musixmatch app bundle', 'en')
    ).toMatch(/signing secret/i);
  });
});
