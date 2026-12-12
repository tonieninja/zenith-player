import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeAll, expect, it, vi } from 'vitest';

const h = vi.hoisted(() => ({ asked: [] as string[], broken: true }));

vi.mock('../api/playlistManager', async (orig) => ({
  ...(await orig<typeof import('../api/playlistManager')>()),
  listAllPlaylists: vi.fn(async () =>
    ['VLPLmine', 'VLPLbroken'].map((id) => ({
      id,
      title: id,
      subtitle: '',
      cover: '',
      count: 0,
      kind: 'saved',
      editable: false,
    }))
  ),
  loadPlaylistDetails: vi.fn(async (id: string) => {
    h.asked.push(id);
    if (id === 'VLPLbroken' && h.broken) throw new Error('HTTP 500');
    return { title: id, description: '', privacy: null, owned: id === 'VLPLmine', entries: [] };
  }),
}));

import { PlaylistManager } from '../components/PlaylistManager';

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});

it('asks who owns a saved playlist once, and again only after a failure', async () => {
  const host = document.createElement('div');
  document.body.appendChild(host);
  const root = createRoot(host);
  const show = (ownerName: string) =>
    act(async () => {
      root.render(
        <PlaylistManager lang="en" ownerName={ownerName} onClose={() => {}} onPlay={() => {}} />
      );
      await new Promise((r) => setTimeout(r, 0));
    });
  await show('Ada');
  expect(h.asked.sort()).toEqual(['VLPLbroken', 'VLPLmine']);
  h.broken = false;
  await show('Ada L');
  expect(h.asked.sort()).toEqual(['VLPLbroken', 'VLPLbroken', 'VLPLmine']);
  await show('Ada Lovelace');
  expect(h.asked).toHaveLength(3);
  act(() => root.unmount());
  host.remove();
});
