// @vitest-environment jsdom
import { beforeEach, expect, it, vi } from 'vitest';
import type { Track } from '../api/youtube';

const song = (id: string) => ({ id, type: 'track', title: id, artist: 'a', cover: '' }) as Track;
const ids = (...names: string[]) => names.map((n) => song(n.repeat(11)));
let files: string[] = [];
let mix: Track[] = [];
let metered = false;
const downloadAll = vi.fn((_list: string, tracks: Track[], _auto: boolean) => {
  files.push(...tracks.map((t) => t.id));
  return Promise.resolve({ saved: tracks.length, failed: 0, error: undefined });
});

vi.mock('@tauri-apps/api/core', () => ({ invoke: () => Promise.resolve(metered) }));
vi.mock('../api/localRecs', () => ({ getOfflineMix: () => Promise.resolve(mix) }));
vi.mock('../plugins/offlineDownloads', () => ({
  listDownloads: () => Promise.resolve(files.map((id) => ({ id }))),
  deleteDownload: (id: string) => {
    files = files.filter((f) => f !== id);
    return Promise.resolve();
  },
  downloadAll: (...a: Parameters<typeof downloadAll>) => downloadAll(...a),
  getBulk: () => null,
}));

import { autoLiked, setMixSize, syncAutoDownloads } from '../plugins/autoDownloads';
import { dropLiked, inOfflineMix, keepDownloads, refuseDownload } from '../plugins/downloadMarks';

const sync = (favorites: Track[] = [], playing: string | null = null) =>
  syncAutoDownloads({ lang: 'en', favorites, playing, keep: () => true });
const have = () => files.map((f) => f[0]).join('');

beforeEach(() => {
  localStorage.clear();
  autoLiked.reset();
  files = [];
  mix = [];
  metered = false;
  downloadAll.mockClear();
});

it('does nothing on its own and nothing over a metered connection', async () => {
  await sync(ids('a'));
  autoLiked.set(true);
  metered = true;
  await sync(ids('a'));
  expect(downloadAll).not.toHaveBeenCalled();
  metered = false;
  await sync(ids('a'));
  expect(have()).toBe('a');
});

it('deletes the file of a song removed from favorites, but not one downloaded on request', async () => {
  autoLiked.set(true);
  await sync(ids('a', 'b', 'c'));
  keepDownloads([song('b'.repeat(11)).id]);
  for (const t of ids('a', 'b')) dropLiked(t.id);
  await sync(ids('c'), 'a'.repeat(11));
  expect(have()).toBe('abc');
  await sync(ids('c'));
  expect(have()).toBe('bc');
});

it('a heart taken off and given back keeps the file', async () => {
  autoLiked.set(true);
  await sync(ids('a'));
  dropLiked('a'.repeat(11));
  await sync(ids('a'));
  expect(have()).toBe('a');
  expect(downloadAll).toHaveBeenCalledTimes(1);
});

it('favorites downloaded in the same run as the mix are still known as favorites', async () => {
  autoLiked.set(true);
  setMixSize(25);
  mix = ids('m');
  await sync(ids('a'));
  expect(have()).toBe('am');
  dropLiked('a'.repeat(11));
  await sync();
  expect(have()).toBe('m');
});

it('a file deleted by hand does not come back', async () => {
  autoLiked.set(true);
  await sync(ids('a', 'b'));
  files = files.slice(1);
  refuseDownload('a'.repeat(11));
  await sync(ids('a', 'b'));
  expect(have()).toBe('b');
});

it('swaps the mix once a day and clears it when turned off', async () => {
  vi.useFakeTimers({ toFake: ['Date'] });
  setMixSize(25);
  files = ['z'.repeat(11)];
  mix = ids('a', 'b');
  await sync();
  expect(have()).toBe('zab');
  mix = ids('b', 'c');
  await sync();
  expect(have()).toBe('zab');
  vi.setSystemTime(Date.now() + 86_400_001);
  await sync();
  expect(have()).toBe('zbc');
  expect(inOfflineMix(files).map((f) => f[0])).toEqual(['b', 'c']);
  setMixSize(0);
  await sync();
  expect(have()).toBe('z');
  vi.useRealTimers();
});
