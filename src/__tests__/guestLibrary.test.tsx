import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
const toasts: { text: string; click?: () => void }[] = [];
vi.mock('../components/Toast', () => ({
  pushToast: (text: string, _kind: string, _ms: number, action?: { onClick: () => void }) =>
    toasts.push({ text, click: action?.onClick }),
}));

import { guestArtists, inLibrary, type Track } from '../api/youtube';
import { translations } from '../i18n';
import { rememberEpisode } from '../utils/episodes';
import { guestSections, saveAsGuest, useGuestLibrary } from '../utils/guestLibrary';

const item = (id: string, type: Track['type']) =>
  ({ id, type, title: id, artist: 'A', cover: '', coverLarge: 'x' }) as Track;
const shown = async (c: Parameters<typeof guestSections>[0], favs: Track[] = []) =>
  (await guestSections(c, favs, 'en')).map((s) => `${s.title}:${s.items.map((x) => x.id).join()}`);

function Guest({ on }: { on: boolean }) {
  useGuestLibrary('en', on, !on);
  return null;
}
const root = createRoot(document.createElement('div'));
const render = (on: boolean) => act(async () => root.render(<Guest on={on} />));

beforeEach(() => {
  toasts.length = 0;
  invoke.mockReset();
  invoke.mockResolvedValue(null);
});
afterEach(async () => {
  for (const id of ['OLAK5uy_a', 'PLb', 'UCc']) saveAsGuest(id, null);
});

it('keeps albums, playlists and artists without an account, newest first', async () => {
  await render(true);
  act(() => {
    saveAsGuest('OLAK5uy_a', item('MPREb_a', 'album'));
    saveAsGuest('PLb', item('VLPLb', 'playlist'));
    saveAsGuest('UCc', item('UCc', 'artist'));
  });
  expect(inLibrary('OLAK5uy_a')).toBe(true);
  expect(guestArtists().map((a) => a.id)).toContain('UCc');
  expect(await shown('landing', [item('s', 'track')])).toEqual([
    'Playlists:VLPLb',
    'Albums:MPREb_a',
    'Artists:UCc',
    'Favorites:s',
  ]);
  expect(await shown('albums')).toEqual([':MPREb_a']);
  expect(await shown('podcasts')).toEqual([]);
  expect(localStorage.getItem('zenith_guest_library')).not.toContain('coverLarge');
  act(() => saveAsGuest('OLAK5uy_a', null));
  expect(inLibrary('OLAK5uy_a')).toBe(false);
});

it('saved podcasts come with their newest episodes, without the ones already played', async () => {
  invoke.mockImplementation(async (_: string, args: { browseId: string }) => ({
    tracks: [1, 2, 3, 4].map((n) => item(`${args.browseId}-${n}`, 'track')),
    albumArtist: `Show ${args.browseId}`,
  }));
  for (const id of ['MPSPa', 'MPSPb']) saveAsGuest(id, item(id, 'podcast'));
  rememberEpisode({ id: 'MPSPb-1', show: 'MPSPb' }, 600, 600);
  const [fresh, shows] = await guestSections('podcasts', [], 'en');
  expect(fresh.title).toBe('New episodes');
  expect(fresh.items.map((x) => x.id).join()).toBe('MPSPa-1,MPSPb-2,MPSPa-2,MPSPb-3,MPSPa-3');
  expect(fresh.items[0]).toMatchObject({ artist: 'Show MPSPa', show: 'MPSPa' });
  expect([shows.title, ...shows.items.map((x) => x.id)]).toEqual(['Podcasts', 'MPSPb', 'MPSPa']);
  for (const id of ['MPSPa', 'MPSPb']) saveAsGuest(id, null);
});

it('history comes from this computer', async () => {
  invoke.mockResolvedValue([item('v', 'track')]);
  expect(await shown('history')).toEqual(['History:v']);
  expect(invoke).toHaveBeenCalledWith('db_recent');
});

it('after signing in the account counts, and moving there is a click away', async () => {
  await render(true);
  act(() => saveAsGuest('UCc', item('UCc', 'artist')));
  await render(false);
  expect(inLibrary('UCc')).toBe(false);
  expect(toasts.map((x) => x.text)).toEqual(['Saved on this computer before signing in: 1']);
  expect(invoke).not.toHaveBeenCalledWith('ytm_action', expect.anything());
  await act(async () => toasts[0].click?.());
  expect(invoke).toHaveBeenCalledWith(
    'ytm_action',
    expect.objectContaining({ endpoint: 'subscription/subscribe' })
  );
  expect(toasts.at(-1)?.text).toBe(translations.en.guestMoved);
  expect(await shown('artists')).toEqual([]);
});

it('someone signed in from the start is not asked', async () => {
  saveAsGuest('UCc', item('UCc', 'artist'));
  const other = createRoot(document.createElement('div'));
  await act(async () => other.render(<Guest on={false} />));
  expect(toasts).toEqual([]);
});
