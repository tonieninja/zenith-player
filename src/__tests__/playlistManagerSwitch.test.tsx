import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import type { PlaylistDetails } from '../api/playlistManager';

const h = vi.hoisted(() => ({
  details: (title: string, privacy: 'PUBLIC' | 'PRIVATE') =>
    ({ title, description: `opis ${title}`, privacy, owned: true, entries: [] }) as PlaylistDetails,
  releaseB: null as (() => void) | null,
  update: vi.fn(async () => undefined),
}));

vi.mock('../api/playlistManager', async (orig) => ({
  ...(await orig<typeof import('../api/playlistManager')>()),
  listAllPlaylists: vi.fn(async () =>
    ['A', 'B'].map((x) => ({
      id: `VLPL${x}`,
      title: x,
      subtitle: '',
      cover: '',
      count: 0,
      kind: 'created',
      editable: true,
    }))
  ),
  updatePlaylistDetails: h.update,
  loadPlaylistDetails: vi.fn(
    async (id: string, _lang: string, _n?: number, onPart?: (d: PlaylistDetails) => void) => {
      if (id === 'VLPLA') return h.details('A', 'PUBLIC');
      // B pokazuje pierwszą stronę i czeka na resztę, jak długa playlista
      onPart?.(h.details('B', 'PRIVATE'));
      await new Promise<void>((r) => (h.releaseB = r));
      return h.details('B', 'PRIVATE');
    }
  ),
}));

import { PlaylistManager } from '../components/PlaylistManager';

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});

const flush = () => act(async () => void (await new Promise((r) => setTimeout(r, 0))));
const rows = () => [...document.querySelectorAll<HTMLButtonElement>('.pm-list-row')];
const saveBtn = () =>
  [...document.querySelectorAll<HTMLButtonElement>('.pm-main button')].find(
    (b) => b.textContent === 'Save changes'
  )!;

describe('playlist manager switching playlists', () => {
  it('never carries the previous playlist name or privacy into the one still loading', async () => {
    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    await act(async () =>
      root.render(
        <PlaylistManager lang="en" ownerName={null} onClose={() => {}} onPlay={() => {}} />
      )
    );
    await flush();
    await act(async () => rows()[0].click());
    await flush();
    expect(document.querySelector<HTMLInputElement>('.pm-main input')!.value).toBe('A');

    await act(async () => rows()[1].click());
    await flush();
    const title = document.querySelector<HTMLInputElement>('.pm-main input');
    expect(title?.value ?? '').not.toBe('A');
    expect(saveBtn().disabled).toBe(true);
    act(() => saveBtn().click());
    expect(h.update).not.toHaveBeenCalled();

    await act(async () => h.releaseB?.());
    await flush();
    expect(document.querySelector<HTMLInputElement>('.pm-main input')!.value).toBe('B');
    act(() => saveBtn().click());
    await flush();
    expect(h.update).not.toHaveBeenCalled();

    act(() => root.unmount());
    host.remove();
  });
});
