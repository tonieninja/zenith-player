// @vitest-environment jsdom
import { beforeEach, expect, it, vi } from 'vitest';

const FILE = 'abcdefghijL';
const BASE = 'http://127.0.0.1:1234/cover/key/';
const sent: Record<string, unknown>[] = [];
let art: string | null = null;
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (cmd: string, args?: Record<string, unknown>) => {
    if (cmd === 'cover_cache_base') return BASE;
    if (cmd === 'local_art') return art;
    if (cmd === 'mpris_update') sent.push(args!);
    return null;
  },
}));
vi.mock('../audio/engine', () => ({ isNativeAudio: () => true }));

const { backdropUrl, coverAttrs, initCoverCache, trackCover } = await import('../utils/covers');
const { mediaSessionPlugin } = await import('../plugins/mediaSession');

beforeEach(async () => {
  Object.assign(window, { __TAURI_INTERNALS__: {} });
  await initCoverCache();
  sent.length = 0;
});

it('asks the app for covers of files from the disk', () => {
  expect(coverAttrs({ id: FILE, cover: '' }, 'thumb').src).toBe(`${BASE}120/local%3A${FILE}`);
  expect(trackCover({ id: FILE })).toBe(`${BASE}544/local%3A${FILE}`);
  expect(trackCover({ id: FILE, cover: 'https://x/y.jpg' })).toBe('https://x/y.jpg');
  expect(trackCover({ id: 'dQw4w9WgXcQ' })).toBe('');
});

it('takes the blurred backdrop of any cover that goes through the app', () => {
  const net = 'https://yt3.googleusercontent.com/a/b=w120-h120';
  const url = (cover: string) => backdropUrl(coverAttrs({ id: 'x', cover }).src);
  expect(url(net)).toBe(`${BASE}40/${encodeURIComponent(net)}`);
  expect(backdropUrl(coverAttrs({ id: FILE }).src)).toBe(`${BASE}40/local%3A${FILE}`);
  expect(url('https://example.com/a.jpg')).toBe('');
});

const settled = () => new Promise((r) => setTimeout(r));
const info = (id: string) => ({
  id,
  title: 't',
  artist: 'a',
  coverUrl: trackCover({ id }),
  position: 0,
  duration: 10,
  isPlaying: true,
});

it('tells the system once about a song change that also changes playback', async () => {
  mediaSessionPlugin.onNowPlaying!(info('dQw4w9WgXcQ'));
  mediaSessionPlugin.onPlayStateChange!(false);
  await settled();
  expect(sent).toMatchObject([{ trackId: 'dQw4w9WgXcQ', playing: false }]);
});

it('gives the system panel a file instead of the local server address', async () => {
  art = 'file://C:\\covers\\1.jpg';
  mediaSessionPlugin.onNowPlaying!(info(FILE));
  await settled();
  expect(sent.map((x) => x.art)).toEqual([null, art]);
  art = null;
  mediaSessionPlugin.onNowPlaying!(info('bbbbbbbbbbL'));
  await settled();
  expect(sent.slice(2).map((x) => x.art)).toEqual([null]);
});
