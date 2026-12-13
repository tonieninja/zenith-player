// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Track } from '../api/youtube';
import { ago } from '../utils/ago';

const invoke = vi.hoisted(() => vi.fn());
const on = vi.hoisted(() => ({ history: true }));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('../plugins', () => ({ pluginManager: { isEnabled: () => on.history } }));

const { OwnPlays } = await import('../components/ui/OwnPlays');
const { ownPlaysChanged, ownPlaysReset } = await import('../utils/ownPlays');

const song = (id: string, title = id): Track => ({
  id,
  type: 'track',
  title,
  artist: 'A',
  cover: '',
});
let root: Root;
let host: HTMLElement;
const heard: Record<string, number> = {};
const asked = () =>
  invoke.mock.calls.map(([, a]) => (a as { songs: Track[] }).songs.map((s) => s.id));
const rows = [song('a', 'Song'), song('b', 'song'), song('c')];
const settle = () => act(() => new Promise((r) => setTimeout(r, 5)));
const show = async () => {
  await act(async () =>
    root.render(
      <>
        {rows.map((x) => (
          <OwnPlays key={x.id} track={x} />
        ))}
      </>
    )
  );
  await settle();
};
const labels = () => [...host.querySelectorAll('.own-plays')].map((x) => x.textContent);

beforeEach(() => {
  (globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.body.appendChild(document.createElement('div'));
  root = createRoot(host);
  on.history = true;
  Object.assign(heard, { a: 2, b: 2, c: 0 });
  invoke.mockReset();
  invoke.mockImplementation(async (_: string, a: { songs: Track[] }) =>
    a.songs.map((s) => ({ plays: heard[s.id], last: heard[s.id] ? Date.now() : null }))
  );
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  ownPlaysReset();
});

it('asks for all rows at once and only refreshes the song that was played', async () => {
  await show();
  expect(asked()).toEqual([['a', 'b', 'c']]);
  expect(labels()).toEqual(['2× • this minute', '2× • this minute', '']);
  // to samo nagranie bywa na liście pod innym id
  Object.assign(heard, { a: 3, b: 3 });
  ownPlaysChanged(rows[0]);
  await settle();
  expect(asked()[1]).toEqual(['a', 'b']);
  expect(labels()[1]).toContain('3×');
  Object.assign(heard, { a: 0, b: 0 });
  act(() => ownPlaysReset());
  await settle();
  expect(labels()).toEqual(['', '', '']);
});

it('shows nothing while the listening history is off', async () => {
  on.history = false;
  await show();
  expect(invoke).not.toHaveBeenCalled();
  expect(host.innerHTML).toBe('');
});

it('says how long ago by the calendar', () => {
  const now = new Date(2026, 11, 13, 9, 0).getTime();
  const at = (d: number, h: number) => new Date(2026, 11, d, h).getTime();
  expect(ago(at(13, 7), 'en', now)).toBe('2 hr. ago');
  expect(ago(at(12, 23), 'pl', now)).toBe('wczoraj');
  expect(ago(at(10, 23), 'pl', now)).toBe('3 dni temu');
  expect(ago(at(3, 9), 'de', now)).toBe('letzte Woche');
  expect(ago(new Date(2024, 5, 1).getTime(), 'fr', now)).toBe('il y a 2 a');
  // zegar cofnięty po zapisie nie może dać czasu w przyszłości
  expect(ago(now + 5000, 'en', now)).toBe('this minute');
});
