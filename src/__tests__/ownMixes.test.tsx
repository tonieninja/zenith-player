import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';

const answers: Record<string, (args: never) => unknown> = {};
const calls: [string, unknown][] = [];
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (cmd: string, args: never) => {
    calls.push([cmd, args]);
    return answers[cmd]?.(args);
  },
}));
const toasts = vi.hoisted(() => [] as string[]);
vi.mock('../components/Toast', () => ({ pushToast: (text: string) => toasts.push(text) }));

import { artistRadioId, ownMixShelf, ownMixTracks, pickRadio } from '../api/ownMixes';
import { isEditablePlaylist, loadPlaylistItems, type Track } from '../api/youtube';
import { CreditsDialog } from '../components/CreditsDialog';
import { TastePicker } from '../components/TastePicker';
import { translations } from '../i18n';

const lib = (id: string) => ({
  id,
  title: id,
  artist: 'A',
  album: null,
  durationSec: null,
  cover: null,
  addedAt: 0,
  plays: 3,
  lastPlayed: 5,
  tags: [],
});
const song = (id: string, artistId: string) =>
  ({ id, type: 'track', title: id, artist: artistId, artistId, cover: '' }) as Track;
const songs = (who: string, n: number) =>
  Array.from({ length: n }, (_, i) => song(`${who}-${i}`, who));

it('shows only the mixes with songs, each with another cover, and opens them as lists', async () => {
  answers.own_mixes = () => ({
    part: 2,
    day: [lib('aaaaaaaaaaa'), lib('bbbbbbbbbbb')],
    repeat: [lib('aaaaaaaaaaa'), lib('bbbbbbbbbbb')],
    forgotten: [],
    year: [lib('ccccccccccc')],
  });
  const [shelf] = await ownMixShelf('en', new Date(2026, 11, 12, 19));
  expect(shelf.items.map((x) => [x.id, x.artist])).toEqual([
    ['mix:day', 'Saturday, evening'],
    ['mix:repeat', 'Last 30 days'],
    ['mix:year', 'December 2025'],
  ]);
  expect(new Set(shelf.items.map((x) => x.coverLarge)).size).toBe(3);
  const list = await loadPlaylistItems('mix:repeat', 'en');
  expect(list.items.map((x) => x.id)).toEqual(['aaaaaaaaaaa', 'bbbbbbbbbbb']);
  expect(isEditablePlaylist('mix:repeat')).toBe(false);
  expect(await ownMixTracks('mix:other', 'en')).toEqual([]);
});

it('the sliders decide how many songs come from the picked artists and which are known', () => {
  const own = [songs('S1', 40), songs('S2', 40)];
  const similar = [[...songs('X', 10), ...songs('Y', 10)], songs('Z', 10)];
  const bySeeds = (l: Track[]) => l.filter((t) => t.artistId!.startsWith('S')).length;
  const pick = (known: number, varied: number, heard = (_: Track) => false) =>
    pickRadio(own, similar, known, varied, heard);
  const close = pick(1, 0);
  expect(close).toHaveLength(50);
  expect(bySeeds(close)).toBe(38);
  expect(bySeeds(close.slice(0, 8))).toBe(6);
  // każdy obcy wykonawca ma najwyżej jeden utwór, a resztę miejsca wypełniają wybrani
  const wide = pick(1, 2);
  expect(wide.filter((t) => t.artistId === 'X')).toHaveLength(1);
  expect(new Set(wide.map((t) => t.id)).size).toBe(wide.length);

  const heard = (t: Track) => /-[02468]$/.test(t.id);
  expect(pick(2, 1, heard).some(heard)).toBe(false);
  const known = pick(0, 1, heard).filter((t) => !t.artistId!.startsWith('S'));
  expect(known.length).toBeGreaterThan(0);
  expect(known.every(heard)).toBe(true);
});

it('builds the radio from the songs and the radio of every artist', async () => {
  const page = (id: string) => ({
    sections: [],
    header: { name: id, songsId: `VLsongs${id}`, radioId: `RDEM${id}` },
  });
  answers.ytm_browse_page = () => page('x');
  answers.ytm_playlist_page = (a: { browseId: string }) => ({
    tracks: songs(a.browseId.replace('VLsongs', ''), 12),
    next: null,
    empty: false,
    albumArtist: '',
  });
  answers.ytm_next_queue = () => ({ tracks: songs('other', 9), chips: [] });
  answers.db_own_plays = (a: { songs: unknown[] }) => a.songs.map(() => ({ plays: 0, last: null }));
  const id = artistRadioId(['UCa', 'UCb'], 1, 1);
  expect(id).toBe('mix:radio:11:UCa,UCb');
  calls.length = 0;
  const list = await ownMixTracks(id, 'en');
  expect(calls.filter(([c]) => c === 'db_own_plays')).toHaveLength(1);
  expect(list.length).toBeGreaterThan(0);
  expect(new Set(list.map((t) => t.id)).size).toBe(list.length);
});

it('credits show every heading, and say it when there are none', async () => {
  const el = document.body.appendChild(document.createElement('div'));
  const root = createRoot(el);
  const show = (id: string) =>
    act(async () =>
      root.render(<CreditsDialog lang="en" track={song(id, 'A')} onClose={() => {}} />)
    );
  answers.ytm_credits = () => [{ title: 'Written by', names: ['Ann', 'Bob'] }];
  await show('one');
  expect(document.querySelector('.credits')?.textContent).toBe('Written byAnnBob');
  answers.ytm_credits = () => [];
  await show('two');
  expect(document.body.textContent).toContain(translations.en.creditsEmpty);
  act(() => root.unmount());
});

it('sends the picked artists together with everything that was shown', async () => {
  const el = document.createElement('div');
  const pick = (n: string) => ({ name: n, cover: '', selection: `s${n}`, impression: `i${n}` });
  answers.ytm_taste = () => [pick('1'), pick('2'), pick('3')];
  let saved = 0;
  await act(async () =>
    createRoot(el).render(<TastePicker lang="en" onSaved={() => (saved += 1)} />)
  );
  const buttons = () => [...el.querySelectorAll('button')];
  expect(buttons().at(-1)!.disabled).toBe(true);
  act(() => buttons()[0].click());
  act(() => buttons()[2].click());
  act(() => buttons()[0].click());
  await act(async () => buttons().at(-1)!.click());
  expect(calls.at(-1)).toEqual([
    'ytm_taste_save',
    { lang: 'en', shown: ['i1', 'i2', 'i3'], picked: ['s3'] },
  ]);
  expect([saved, toasts.at(-1)]).toEqual([1, translations.en.tasteSaved]);
});
