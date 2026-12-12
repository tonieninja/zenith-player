import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeAll, expect, it, vi } from 'vitest';

const rows = Array.from({ length: 6000 }, (_, i) => ({
  id: `v${i}`,
  title: `Song ${i}`,
  artist: 'Band',
  addedAt: i,
  plays: 0,
  tags: [],
}));
const limits: (number | null)[] = [];
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (cmd: string, args?: { query: { limit: number | null } }) => {
    if (cmd !== 'lib_query') return [];
    const limit = args!.query.limit;
    limits.push(limit);
    return rows.slice(0, limit ?? undefined);
  },
}));

const { LocalLibrary } = await import('../components/LocalLibrary');

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
});

it('plays from the whole library while only a part of it is on the page', async () => {
  const onPlay = vi.fn();
  const root = createRoot(document.body.appendChild(document.createElement('div')));
  await act(async () =>
    root.render(<LocalLibrary lang="en" onClose={() => undefined} onPlay={onPlay} />)
  );
  expect(limits).toEqual([200, null]);
  const shown = document.querySelectorAll<HTMLElement>('.local-lib-row');
  expect(shown.length).toBeGreaterThan(10);
  expect(shown.length).toBeLessThan(100);
  await act(async () => shown[3].querySelector('button')!.click());
  const [tracks, index] = onPlay.mock.calls[0];
  expect(tracks).toHaveLength(6000);
  expect(tracks[index].id).toBe('v3');
  act(() => root.unmount());
});
