import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }));
let push: (e: { payload: unknown }) => void = () => {};
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (_name: string, cb: typeof push) => {
    push = cb;
    return () => {};
  }),
}));
const getLyrics = vi.fn();
vi.mock('../lyrics/fetch', () => ({
  getLyrics: (...a: unknown[]) => getLyrics(...a),
  lyricsUnreachable: (r: { offline?: boolean } | null) => !!r?.offline,
}));

import { headlessLyrics, listenHeadless, type HeadlessNow } from '../utils/headlessFeed';

const now = (id: string, d: number | null = 180): HeadlessNow => ({
  track: { id, type: 'track', title: 'T', artist: 'A', cover: '' },
  t: 5,
  d,
  playing: true,
  rate: 1,
  volume: 0.8,
});

beforeEach(() => {
  localStorage.clear();
  getLyrics.mockReset();
});

describe('the mini player without the main window', () => {
  it('takes the song from the engine and skips a message without one', async () => {
    const seen: string[] = [];
    await listenHeadless((n) => seen.push(n.track.id));
    push({ payload: null });
    push({ payload: { track: null } });
    push({ payload: now('aaaaaaaaaaa') });
    expect(seen).toEqual(['aaaaaaaaaaa']);
  });

  it('asks for the lyrics once per song, also when there are none', async () => {
    localStorage.setItem('zenith_lang', 'pl');
    getLyrics.mockResolvedValue({ synced: [{ time: 1, text: 'la' }] });
    const first = await headlessLyrics(now('aaaaaaaaaaa'));
    expect(getLyrics).toHaveBeenCalledWith(
      expect.objectContaining({ id: 'aaaaaaaaaaa', durationSec: 180 }),
      'pl',
      'Auto'
    );
    expect(await headlessLyrics(now('aaaaaaaaaaa'))).toEqual(first);
    getLyrics.mockResolvedValue(null);
    expect(await headlessLyrics(now('bbbbbbbbbbb'))).toBeNull();
    expect(await headlessLyrics(now('bbbbbbbbbbb'))).toBeNull();
    expect(getLyrics).toHaveBeenCalledTimes(2);
  });

  it('asks again after a lost network', async () => {
    getLyrics.mockResolvedValueOnce({ offline: true }).mockResolvedValueOnce({ plain: 'la' });
    expect(await headlessLyrics(now('aaaaaaaaaaa', null))).toEqual({ offline: true });
    expect(await headlessLyrics(now('aaaaaaaaaaa', null))).toEqual({ plain: 'la' });
  });
});
