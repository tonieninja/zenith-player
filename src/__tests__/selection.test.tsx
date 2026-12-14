import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: async () => [] }));

const { ResultList } = await import('../components/ui/ResultList');
const { setListActions } = await import('../utils/listActions');
const { clearSelection, selectAllRows } = await import('../hooks/useSelection');
const { translations } = await import('../i18n');
import type { Track } from '../api/youtube';

const track = (n: number, type: Track['type'] = 'track'): Track => ({
  id: type === 'track' ? `video00000${n}` : `MPREb_${n}`,
  type,
  title: `t${n}`,
  artist: '',
  cover: '',
});
const items = [track(0), track(1), track(2, 'album'), track(3), track(4), track(5)];

let root: Root;
const played = vi.fn();
const enqueue = vi.fn();
const add = vi.fn(async () => true);
const render = (rows = items) =>
  act(async () => root.render(<ResultList items={rows} badge={() => null} onClick={played} />));
const rows = () => [...document.querySelectorAll<HTMLElement>('.search-result-row')];
const click = (i: number, init: MouseEventInit = {}) =>
  act(async () => {
    rows()[i].dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, ...init }));
  });
const picked = () =>
  rows()
    .map((r, i) => (r.getAttribute('aria-pressed') === 'true' ? i : -1))
    .filter((i) => i >= 0);
const bar = () => document.querySelector<HTMLElement>('[data-testid="selection-bar"]');
const button = (label: string) =>
  [...bar()!.querySelectorAll('button')].find((b) => b.textContent?.includes(label))!;

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
});
beforeEach(async () => {
  vi.clearAllMocks();
  setListActions({
    t: translations.en,
    enqueue,
    refresh: () => undefined,
    targets: [{ key: 'PL1', section: 'YouTube Music', label: 'Mine', online: true, add }],
  });
  root = createRoot(document.body.appendChild(document.createElement('div')));
  await render();
});
afterEach(async () => {
  await act(async () => root.unmount());
  document.body.innerHTML = '';
});

it('plays on a plain click and selects with Ctrl', async () => {
  await click(0);
  expect(played).toHaveBeenCalledTimes(1);
  expect(bar()).toBeNull();
  await click(1, { ctrlKey: true });
  await click(3);
  expect(picked()).toEqual([1, 3]);
  expect(played).toHaveBeenCalledTimes(1);
  await click(1);
  await click(3);
  expect(bar()).toBeNull();
});

it('picks a range with Shift, shrinks it and leaves albums out', async () => {
  await click(1, { ctrlKey: true });
  await click(5, { shiftKey: true });
  expect(picked()).toEqual([1, 3, 4, 5]);
  await click(3, { shiftKey: true });
  expect(picked()).toEqual([1, 3]);
  await click(0, { shiftKey: true });
  expect(picked()).toEqual([0, 1]);
  await click(2);
  expect(played).toHaveBeenCalledTimes(1);
});

it('adds a second range with Ctrl+Shift', async () => {
  await click(0, { ctrlKey: true });
  await click(4, { ctrlKey: true });
  await click(5, { ctrlKey: true, shiftKey: true });
  expect(picked()).toEqual([0, 4, 5]);
});

it('selects all and clears from the keyboard handler', async () => {
  expect(selectAllRows()).toBe(false);
  await click(0, { ctrlKey: true });
  await act(async () => void selectAllRows());
  expect(picked()).toEqual([0, 1, 3, 4, 5]);
  await act(async () => void clearSelection());
  expect(picked()).toEqual([]);
  expect(clearSelection()).toBe(false);
});

it('sends songs to the queue in the order of the list', async () => {
  await click(4, { ctrlKey: true });
  await click(1, { ctrlKey: true });
  await act(async () => button('Add to queue').click());
  expect(enqueue.mock.calls[0][0].map((x: Track) => x.title)).toEqual(['t1', 't4']);
  expect(bar()).toBeNull();
});

it('keeps the selection when adding to a playlist fails', async () => {
  await click(0, { ctrlKey: true });
  const pick = async () => {
    await act(async () => button('Add to playlist').click());
    const item = [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find(
      (x) => x.textContent === 'Mine'
    );
    await act(async () => item!.click());
  };
  add.mockResolvedValueOnce(false);
  await pick();
  expect(picked()).toEqual([0]);
  await pick();
  expect(add).toHaveBeenCalledTimes(2);
  expect(bar()).toBeNull();
});

it('forgets the selection when the rows under it change', async () => {
  await click(1, { ctrlKey: true });
  await render([...items, track(6)]);
  expect(picked()).toEqual([1]);
  await render([...items].reverse());
  expect(picked()).toEqual([]);
});
