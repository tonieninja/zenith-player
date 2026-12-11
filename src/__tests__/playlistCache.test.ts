import { beforeEach, describe, expect, it, vi } from 'vitest';

const invokeMock = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args?: unknown) => invokeMock(cmd, args),
}));
vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(async () => {}),
  emitTo: vi.fn(async () => {}),
  listen: vi.fn(async () => () => {}),
}));

import { invalidateLibraryCache, loadPlaylistItems, prefetchPlaylist } from '../api/youtube';

const page = (ids: string[], next: string | null = null) => ({
  tracks: ids.map((id) => ({ id, type: 'track', title: id, artist: 'Artist', cover: '' })),
  next,
  empty: false,
  albumArtist: '',
});
const requests = () => invokeMock.mock.calls.filter(([cmd]) => cmd === 'ytm_playlist_page');

describe('playlist cache', () => {
  beforeEach(() => {
    invalidateLibraryCache();
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(page(['aaaaaaaaaaa', 'bbbbbbbbbbb']));
  });

  it('opens the same playlist again without a request and still fills the view', async () => {
    const first = await loadPlaylistItems('VLPLcached', 'en');
    const onPage = vi.fn();
    const again = await loadPlaylistItems('VLPLcached', 'en', onPage);
    expect(requests()).toHaveLength(1);
    expect(again).toBe(first);
    expect(onPage).toHaveBeenCalledWith(first.items, undefined);
    await loadPlaylistItems('VLPLcached', 'en', undefined, undefined, true);
    expect(requests()).toHaveLength(2);
    invalidateLibraryCache();
    await loadPlaylistItems('VLPLcached', 'en');
    expect(requests()).toHaveLength(3);
  });

  it('never keeps liked songs, mixes or a list cut short', async () => {
    await loadPlaylistItems('VLLM', 'en');
    await loadPlaylistItems('VLLM', 'en');
    expect(requests()).toHaveLength(2);
    invokeMock.mockReset();
    invokeMock
      .mockResolvedValueOnce(page(['aaaaaaaaaaa'], 'next-token'))
      .mockRejectedValueOnce('error sending request')
      .mockResolvedValue(page(['aaaaaaaaaaa']));
    expect((await loadPlaylistItems('VLPLpartial', 'en')).items).toHaveLength(1);
    await loadPlaylistItems('VLPLpartial', 'en');
    expect(requests()).toHaveLength(3);
  });

  it('a click after hovering waits for the hover request instead of sending another', async () => {
    prefetchPlaylist('VLPLhover', 'en');
    prefetchPlaylist('VLPLhover', 'en');
    const res = await loadPlaylistItems('VLPLhover', 'en');
    expect(res.items.map((t) => t.id)).toEqual(['aaaaaaaaaaa', 'bbbbbbbbbbb']);
    expect(requests()).toHaveLength(1);
    expect(requests()[0][1]).toMatchObject({ browseId: 'VLPLhover', continuation: null });
  });
});
