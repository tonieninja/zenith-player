// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Track } from '../api/youtube';
import { translations } from '../i18n';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

const { PlaylistSuggestions } = await import('../components/feed/PlaylistSuggestions');
const t = translations.en;
const song = (id: string): Track => ({ id, type: 'track', title: id, artist: 'A', cover: '' });

let root: Root;
let host: HTMLElement;
let own: Track[];
const add = vi.fn<(x: Track) => Promise<boolean>>();

const show = () =>
  act(async () =>
    root.render(
      <PlaylistSuggestions
        token="s1"
        items={own}
        keep={(x) => x.id !== 'hidden'}
        onItemClick={() => {}}
        onAdd={add}
      />
    )
  );
const titles = () =>
  [...host.querySelectorAll('.search-result-title')].map((x) => x.textContent ?? '');
const tokens = () => invoke.mock.calls.map(([, a]) => (a as { continuation: string }).continuation);
const click = (label: string) =>
  act(async () =>
    [...host.querySelectorAll('button')]
      .find((b) => (b.getAttribute('aria-label') ?? b.textContent) === label)!
      .click()
  );

beforeEach(() => {
  (globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;
  vi.stubGlobal(
    'IntersectionObserver',
    class {
      constructor(private seen: (e: { isIntersecting: boolean }[]) => void) {}
      observe() {
        this.seen([{ isIntersecting: true }]);
      }
      disconnect() {}
    }
  );
  host = document.body.appendChild(document.createElement('div'));
  root = createRoot(host);
  own = [song('mine')];
  add.mockReset();
  invoke.mockReset();
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
});

it('offers songs that are not on the playlist and takes an added one off the shelf', async () => {
  const pages: Record<string, unknown> = {
    s1: { tracks: ['mine', 'a', 'hidden', 'b'].map(song), next: 's2' },
    s2: { tracks: [song('c')], next: 's3' },
  };
  invoke.mockImplementation(async (_, a: { continuation: string }) => pages[a.continuation]);
  add.mockImplementation(async (x) => {
    own = [...own, x];
    return true;
  });
  await show();
  expect(titles()).toEqual(['a', 'b']);
  await click(`${t.baAdd}: a`);
  expect(add.mock.calls[0][0].id).toBe('a');
  await show();
  expect(titles()).toEqual(['b']);
  // ostatni z porcji dodany, więc następna przychodzi sama
  await click(`${t.baAdd}: b`);
  await show();
  expect(titles()).toEqual(['c']);
  expect(tokens()).toEqual(['s1', 's2']);
});

it('can be refreshed, asks again after a failure and stays away when YouTube has nothing', async () => {
  invoke.mockRejectedValueOnce('HTTP 500');
  await show();
  expect(host.textContent).toContain(t.suggestFailed);
  invoke.mockResolvedValueOnce({ tracks: [song('a')], next: 's2' });
  await click(t.retry);
  expect(titles()).toEqual(['a']);
  invoke.mockResolvedValueOnce({ tracks: [], next: null });
  await click(t.suggestMore);
  expect(tokens()).toEqual(['s1', 's1', 's2']);
  expect(host.innerHTML).toBe('');
});
