// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Section } from '../api/youtube';
import { translations } from '../i18n';
import { togglePin } from '../utils/playlists';

const calls = vi.hoisted(() => ({ invoke: vi.fn(), heard: new Map<string, () => void>() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: calls.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string, cb: () => void) => {
    calls.heard.set(name, cb);
    return () => calls.heard.delete(name);
  },
}));

const { NewReleasesView } = await import('../components/feed/NewReleasesView');
const { ChartsView } = await import('../components/feed/ChartsView');
const { playlistShelf } = await import('../utils/playlists');
const { getCharts } = await import('../api/youtube');
const t = translations.en;

let root: Root;
let host: HTMLElement;
let reply: (cmd: string, a: Record<string, unknown>) => unknown;
const keepAll = (s: Section[]) => s;
const shelf = (s: Section) => (
  <div key={s.title} className="shelf">
    {s.title}: {s.items.map((i) => `${i.title} (${i.artist}, ${i.note})`).join('; ')}
  </div>
);
const show = (filter = keepAll) =>
  act(async () =>
    root.render(<NewReleasesView t={t} lang="en" filter={filter} renderSection={shelf} />)
  );
const status = () => host.querySelector('[role="status"]')!.textContent;
const shelves = () => [...host.querySelectorAll('.shelf')].map((x) => x.textContent);
const release = { id: 'MPREb_1', type: 'album', title: 'First', artist: 'Band', kind: 'Single' };

beforeEach(() => {
  (globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;
  localStorage.clear();
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe() {}
      disconnect() {}
    }
  );
  host = document.body.appendChild(document.createElement('div'));
  root = createRoot(host);
  calls.invoke.mockReset().mockImplementation(async (cmd, a) => reply(cmd, a ?? {}));
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

it('asks to follow someone when nobody is followed, and never checks', async () => {
  reply = (cmd) => (cmd === 'releases_list' ? [] : undefined);
  await show();
  expect(status()).toBe(t.releasesNone);
  expect(calls.invoke.mock.calls.map(([c]) => c)).not.toContain('releases_check');
});

it('pinned artists count as followed and their releases arrive while the check runs', async () => {
  const pin = { id: 'UCband', type: 'artist' as const, title: 'Band', artist: '', cover: '' };
  const album = { ...pin, id: 'MPREb_2', type: 'album' as const };
  playlistShelf.set(togglePin(togglePin(playlistShelf.get(), pin)!, album)!);
  let found: unknown[] = [];
  let done = () => {};
  reply = (cmd) =>
    cmd === 'releases_list'
      ? found
      : cmd === 'releases_check'
        ? new Promise<void>((ok) => (done = ok))
        : undefined;
  await show();
  const followed = calls.invoke.mock.calls.find(([c]) => c === 'releases_follow')![1];
  expect(followed.artists).toEqual([{ id: 'UCband', name: 'Band' }]);
  expect(status()).toBe(t.releasesChecking);
  found = [{ ...release, released: Date.now() }];
  await act(async () => calls.heard.get('zenith-releases')!());
  expect(shelves()).toEqual([`${t.releasesFollowed}: First (Band, Single • this minute)`]);
  await act(async () => done());
  expect(status()).toBe('');
  // ukryty wykonawca: półki nie ma, a opis mówi, że nic nowego
  await show((list) => list.filter((s) => s.title !== t.releasesFollowed));
  expect(shelves()).toEqual([]);
  expect(status()).toBe(t.releasesNothing);
});

it('charts start with the songs of the trending list of the chosen country', async () => {
  const list = (title: string, id: string) => ({ id, type: 'playlist', title, artist: '' });
  reply = (cmd, a) =>
    cmd === 'ytm_browse_page'
      ? {
          sections: [
            {
              title: 'Video charts',
              items: [list('Top 100', 'VLPL100'), list('Trending 20', 'VLPL20')],
            },
          ],
          countries: ['PL', 'ZZ'],
          country: a.params ?? 'PL',
        }
      : cmd === 'ytm_playlist_page'
        ? { tracks: [{ id: 'song0000001', type: 'track', title: String(a.browseId), artist: '' }] }
        : undefined;
  const page = await getCharts('en', 'ZZ');
  expect(page.country).toBe('ZZ');
  expect(page.sections.map((s) => s.title)).toEqual(['Trending 20', 'Video charts']);
  expect(page.sections[0].items[0].title).toContain('PL20');
});

it('a failed chart can be tried again', async () => {
  reply = () => Promise.reject(new Error('HTTP 500'));
  await act(async () =>
    root.render(
      <ChartsView t={t} lang="en" filter={keepAll} onItemClick={() => {}} renderSection={shelf} />
    )
  );
  expect(host.textContent).toContain(t.chartsFailed);
  reply = (cmd) =>
    cmd === 'ytm_browse_page'
      ? { sections: [{ title: 'Top artists', items: [] }], countries: [], country: 'PL' }
      : undefined;
  await act(async () => host.querySelector<HTMLElement>('.empty-state-retry')!.click());
  expect(host.textContent).not.toContain(t.chartsFailed);
});
