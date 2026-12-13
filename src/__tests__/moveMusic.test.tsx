import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Track } from '../api/youtube';

const disk = vi.hoisted(() => ({ body: null as string | null, file: null as unknown }));
const api = vi.hoisted(() => ({
  authed: false,
  searched: [] as string[],
  liked: [] as string[],
  broken: new Set<string>(),
  lm: null as string[] | null,
  collections: new Map<number, string[]>(),
  playlists: [] as { name: string; ids: string[] }[],
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async (cmd: string, args: Record<string, any>) => {
    if (cmd === 'transfer_save') disk.body = args.body;
    if (cmd === 'transfer_load') return disk.body;
    if (cmd === 'spotify_file_lists') return disk.file;
    if (cmd === 'lib_collection_save') {
      const id = api.collections.size + 1;
      api.collections.set(id, [args.name]);
      return id;
    }
    if (cmd === 'lib_collection_add') api.collections.get(args.id)!.push(args.track.id);
    return null;
  }),
}));
vi.mock('../api/youtube', async (orig) => {
  // id z tytułu: „Song 3” → „song3______”
  const track = (title: string, artist: string): Track => ({
    id: title.toLowerCase().replace(/\W/g, '').padEnd(11, '_'),
    type: 'track',
    title,
    artist,
    cover: '',
  });
  return {
    ...(await orig<typeof import('../api/youtube')>()),
    isLoggedIn: async () => api.authed,
    searchSongsStrict: async (q: string) => {
      api.searched.push(q);
      if (q.startsWith('Lost')) return [];
      if (q.startsWith('Maybe')) return [track('Maybe Tomorrow Night', 'Ann')];
      return [track(q.replace(/ ann$/, ''), 'Ann')];
    },
    searchFilterPage: async () => ({ items: [], next: null }),
    setTrackRating: async (id: string) => {
      if (api.broken.has(id)) throw new Error('HTTP 400');
      api.liked.push(id);
    },
    loadPlaylistItems: async () => ({
      items: (api.lm ?? [...api.liked].reverse()).map((id) => ({ id })),
      next: null,
    }),
    createPlaylist: async (name: string) => {
      api.playlists.push({ name, ids: [] });
      return `VLPL${api.playlists.length}`;
    },
  };
});
vi.mock('../api/playlistManager', async (orig) => {
  const add = async (id: string, ids: string[]) => {
    const list = api.playlists[Number(id.slice(4)) - 1].ids;
    list.push(...ids.filter((x) => !list.includes(x)));
  };
  return {
    ...(await orig<typeof import('../api/playlistManager')>()),
    addTracks: add,
    addMissingTracks: add,
  };
});

import {
  dropTransfer,
  finishReview,
  getTransfer,
  loadTransfer,
  pauseTransfer,
  runTransfer,
  startTransfer,
  TRANSFER_SAVED,
} from '../api/transfer';
import { MoveMusic } from '../components/playlists/MoveMusic';

const songs = (...titles: string[]) =>
  titles.map((title) => ({ title, artist: 'Ann', durationSec: null }));
const run = async (job: Promise<unknown>) => {
  await vi.runAllTimersAsync();
  await job;
};

beforeEach(() => {
  vi.useFakeTimers();
  Object.assign(api, {
    authed: false,
    searched: [],
    liked: [],
    broken: new Set(),
    lm: null,
    collections: new Map(),
    playlists: [],
  });
});
afterEach(async () => {
  await dropTransfer();
  vi.useRealTimers();
});

it('a guest moves a data file, decides about the unsure song and keeps the order', async () => {
  disk.file = [
    { name: '', liked: true, tracks: songs('Song 1', 'Song 2', 'Lost') },
    { name: 'Run', liked: false, tracks: songs('Maybe', 'Song 2') },
  ];
  const saved: string[][] = [];
  const onSaved = (e: Event) =>
    saved.push((e as CustomEvent<Track[]>).detail.map((t: Track) => t.id));
  window.addEventListener(TRANSFER_SAVED, onSaved);
  const host = document.body.appendChild(document.createElement('div'));
  const root = createRoot(host);
  const press = async (text: string) => {
    const b = [...document.querySelectorAll('button')].find((x) => x.textContent?.includes(text));
    await act(async () => b!.click());
    await act(async () => void (await vi.runAllTimersAsync()));
  };
  await act(async () => root.render(<MoveMusic lang="en" onClose={() => {}} />));
  await press('Spotify');
  await press('Pick a file');
  expect([...document.querySelectorAll('.move-picks li')].map((l) => l.textContent)).toEqual([
    'Liked songs3',
    'Run2',
  ]);
  await press('Start');
  // ten sam utwór na dwóch listach szukany raz
  expect(api.searched).toEqual(['Song 1 ann', 'Song 2 ann', 'Lost ann', 'Maybe ann']);
  expect(document.querySelector('legend')!.textContent).toContain('Maybe');
  const radios = document.querySelectorAll<HTMLInputElement>('.move-doubts input');
  expect([...radios].map((r) => r.checked)).toEqual([false, true]);
  await act(async () => radios[0].click());
  await press('Save');
  expect(saved).toEqual([['song1______', 'song2______'], []]);
  expect(api.collections.get(1)).toEqual(['Run', 'maybetomorrownight', 'song2______']);
  expect(document.querySelector('[role=status]')!.textContent).toBe('Moved 3 of 4 songs.');
  expect(document.querySelector('.pm-unmatched')!.textContent).toContain('Lost');
  expect(disk.body).toBeNull();
  act(() => root.unmount());
  host.remove();
  window.removeEventListener(TRANSFER_SAVED, onSaved);
});

it('on an account the oldest like goes first, a refused one is counted and a lost one repeated', async () => {
  api.authed = true;
  api.broken.add('song2______');
  api.lm = ['song1______', 'other______', 'another____'];
  const tracks = songs('Song 1', 'Song 2', 'Song 3');
  await run(startTransfer([{ name: 'Liked', liked: true, tracks }], 'about'));
  expect(api.liked).toEqual(['song3______', 'song1______', 'song3______']);
  expect(getTransfer().job).toMatchObject({ phase: 'done', lists: [{ saved: 3, failed: 1 }] });
});

it('without a network it stops and goes on from the first like that failed', async () => {
  api.authed = true;
  const all = ['song1______', 'song2______', 'song3______', 'song4______'];
  all.slice(0, 3).forEach((id) => api.broken.add(id));
  const tracks = songs('Song 1', 'Song 2', 'Song 3', 'Song 4');
  await run(startTransfer([{ name: 'Liked', liked: true, tracks }], 'about'));
  expect(getTransfer()).toMatchObject({ running: false, error: new Error('HTTP 400') });
  expect(getTransfer().job!.lists[0]).toMatchObject({ saved: 1, failed: 0 });
  api.broken.clear();
  await run(runTransfer());
  expect(api.liked).toEqual([...all].reverse());
});

it('a transfer read from the disk neither searches nor creates the playlist again', async () => {
  api.authed = true;
  api.playlists.push({ name: 'Run', ids: ['song1______'] });
  const hit = (id: string) => ({ id, type: 'track', title: id, artist: 'Ann', cover: '' });
  const [a, b] = songs('Song 1', 'Song 2');
  const body = {
    about: 'about',
    lists: [{ name: 'Run', liked: false, songs: [0, 1], target: 'VLPL1' }],
    songs: [{ ...a, hit: hit('song1______') }, b],
    phase: 'matching',
  };
  disk.body = JSON.stringify(body);
  await loadTransfer();
  expect(getTransfer().running).toBe(false);
  await run(runTransfer());
  expect(api.searched).toEqual(['Song 2 ann']);
  expect(api.playlists).toEqual([{ name: 'Run', ids: ['song1______', 'song2______'] }]);
});

it('stopping and going on at once creates one playlist, and a huge one is split', async () => {
  api.authed = true;
  const first = startTransfer([{ name: 'Big', tracks: songs('Song 1', 'Maybe') }], 'about');
  await pauseTransfer();
  await run(Promise.all([first, runTransfer()]));
  expect(getTransfer().job!.phase).toBe('review');
  await run(finishReview());
  expect(api.playlists).toEqual([{ name: 'Big', ids: ['song1______'] }]);

  const many = Array.from({ length: 5001 }, (_, i) => `Song ${i}`);
  void startTransfer([{ name: 'Huge', tracks: songs(...many) }], 'about');
  expect(getTransfer().job!.lists.map((l) => [l.name, l.songs.length])).toEqual([
    ['Huge', 5000],
    ['Huge (2)', 1],
  ]);
});
