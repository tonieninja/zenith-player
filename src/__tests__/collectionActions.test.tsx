import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

type Args = { meta?: { id: string }; endpoint?: string; body?: unknown };
const invoke = vi.fn<(cmd: string, args?: Args) => Promise<unknown>>();
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args?: Args) => invoke(cmd, args),
}));
vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(async () => {}),
  emitTo: vi.fn(async () => {}),
  listen: vi.fn(async () => () => {}),
}));

import {
  clearCaches,
  inLibrary,
  setSaved,
  type OpenedCollection,
  type Track,
} from '../api/youtube';
import { CollectionActions, LibraryButton } from '../components/feed/CollectionActions';
import { translations } from '../i18n';
import { downloadAll, getBulk, stopBulk } from '../plugins/offlineDownloads';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const t = translations.en;
const song = (n: number): Track => ({
  id: `song${String(n).padStart(7, '0')}`,
  type: 'track',
  title: `Song ${n}`,
  artist: 'A',
  cover: '',
});
const songs = (n: number) => Array.from({ length: n }, (_, i) => song(i));
const asked = (cmd: string) => invoke.mock.calls.filter(([c]) => c === cmd).map(([, a]) => a);
let host: HTMLElement;
let root: Root;

beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation(async (cmd) => (cmd === 'downloads_list' ? [] : null));
  clearCaches();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

it('downloads a list one song at a time and skips what is already on disk', async () => {
  let now = 0;
  invoke.mockImplementation(async (cmd) => {
    if (cmd === 'downloads_list') return [{ id: song(1).id }];
    expect(++now).toBe(1);
    await Promise.resolve();
    now -= 1;
    return {};
  });
  expect(await downloadAll('A', [...songs(4), { ...song(9), id: 'local-file' }])).toMatchObject({
    saved: 3,
    failed: 0,
  });
  expect(asked('downloads_add').map((a) => a?.meta?.id)).toEqual([0, 2, 3].map((n) => song(n).id));
  expect(getBulk()).toBeNull();
  // wszystko już jest albo nic nie da się pobrać
  expect(await downloadAll('A', [song(1)])).toMatchObject({ saved: 0, failed: 0 });
});

it('a second list joins the running download, and stop drops what is left', async () => {
  const done: (() => void)[] = [];
  invoke.mockImplementation((cmd) =>
    cmd === 'downloads_list' ? Promise.resolve([]) : new Promise((r) => done.push(() => r({})))
  );
  const first = downloadAll('A', songs(3));
  await vi.waitFor(() => expect(done).toHaveLength(1));
  expect(await downloadAll('B', [song(2), song(7)])).toBeNull();
  expect(getBulk()).toEqual({ lists: ['A', 'B'], done: 0, total: 4 });
  stopBulk();
  expect(getBulk()).toMatchObject({ done: 0, total: 1 });
  done[0]();
  expect(await first).toMatchObject({ saved: 1, failed: 0 });
  expect(asked('downloads_add')).toHaveLength(1);
});

it('gives up after five failures in a row or a full limit, but not over one missing song', async () => {
  const failing = (fail: (n: number) => string | null) => {
    let n = 0;
    invoke.mockReset();
    invoke.mockImplementation(async (cmd) => {
      if (cmd === 'downloads_list') return [];
      const why = fail(n++);
      if (why) throw why;
      return {};
    });
  };
  failing(() => 'no stream for this track');
  expect(await downloadAll('A', songs(20))).toMatchObject({ saved: 0, failed: 5 });
  failing((n) => (n % 2 ? 'no stream for this track' : null));
  expect(await downloadAll('A', songs(10))).toMatchObject({ saved: 5, failed: 5 });
  failing((n) => (n ? 'downloads limit reached' : null));
  expect(await downloadAll('A', songs(9))).toMatchObject({ saved: 1, failed: 1 });
  failing((n) => (n ? null : 'cancelled'));
  expect(await downloadAll('A', songs(2))).toMatchObject({ saved: 1, failed: 0 });
});

it('saves a list and subscribes to a channel, and takes the mark back when YouTube refuses', async () => {
  await setSaved('OLAK5uy_a', true, 'en');
  await setSaved('UCx', true, 'en');
  await setSaved('UCx', false, 'en');
  expect(asked('ytm_action').map((a) => [a?.endpoint, a?.body])).toEqual([
    ['like/like', { target: { playlistId: 'OLAK5uy_a' } }],
    ['subscription/subscribe', { channelIds: ['UCx'] }],
    ['subscription/unsubscribe', { channelIds: ['UCx'] }],
  ]);
  expect(inLibrary('OLAK5uy_a')).toBe(true);
  // strona z pamięci podręcznej mówi jeszcze „subskrybujesz”
  expect(inLibrary('UCx', true)).toBe(false);
  invoke.mockRejectedValue('like/removelike HTTP 400');
  await expect(setSaved('OLAK5uy_a', false, 'en')).rejects.toThrow();
  expect(inLibrary('OLAK5uy_a')).toBe(true);
});

it('the library button follows the change and ignores clicks while it is being sent', async () => {
  let finish = () => {};
  const onSave = vi.fn(
    (id: string, on: boolean) =>
      new Promise<void>((r) => {
        void setSaved(id, on, 'en');
        finish = r;
      })
  );
  act(() => root.render(<LibraryButton id="UCx" saved={false} onSave={onSave} t={t} />));
  const btn = host.querySelector('button')!;
  expect(btn.textContent).toContain(t.subscribe);
  await act(async () => btn.click());
  await act(async () => btn.click());
  expect(onSave).toHaveBeenCalledTimes(1);
  expect(btn.textContent).toContain(t.subscribed);
  expect(btn.title).toBe(t.unsubscribe);
  await act(async () => finish());
  await act(async () => btn.click());
  expect(onSave).toHaveBeenLastCalledWith('UCx', false);
});

it('queues the whole list even when only its first page is on screen', async () => {
  const head = { empty: false, albumArtist: '', title: 'Mix', playlistId: 'PLx', saved: false };
  invoke.mockImplementation(async (cmd, a) => {
    if (cmd !== 'ytm_playlist_page') return null;
    return (a as { continuation: string | null }).continuation
      ? { tracks: [song(2)], next: null, empty: false, albumArtist: '' }
      : { ...head, tracks: [song(0), song(1)], next: 'more' };
  });
  const onQueue = vi.fn();
  const show = (c: OpenedCollection) =>
    act(() =>
      root.render(
        <CollectionActions
          collection={c}
          items={[song(0)]}
          keep={(x) => x.id !== song(1).id}
          onSave={async () => {}}
          onQueue={onQueue}
          onRadio={() => {}}
          t={t}
        />
      )
    );
  const mix = { id: 'VLPLx', type: 'playlist', title: 'Mix', artist: '', cover: '' } as const;
  show({ ...mix, playlistId: 'PLx', saved: false });
  const add = host.querySelector<HTMLElement>(`[aria-label="${t.ctxAddToQueue}"]`)!;
  await act(async () => add.click());
  expect(onQueue.mock.calls[0][0].map((x: Track) => x.id)).toEqual([song(0).id, song(2).id]);
  expect(host.textContent).toContain(t.saveToLibrary);
  // własna playlista i ulubione nie mają czego zapisywać
  show({ ...mix, id: '__favorites' });
  expect(host.textContent).not.toContain(t.saveToLibrary);
});
