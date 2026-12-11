import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeAll, describe, expect, it, vi } from 'vitest';

const load = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async (cmd: string) => (cmd === 'spotify_token_load' ? load() : null)),
}));
vi.mock('../api/playlistManager', async (orig) => ({
  ...(await orig<typeof import('../api/playlistManager')>()),
  listAllPlaylists: vi.fn(async () => []),
}));

import { initSpotifyToken } from '../api/spotify';
import { PlaylistManager } from '../components/PlaylistManager';

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});

const flush = () => act(async () => void (await new Promise((r) => setTimeout(r, 0))));

async function importDialogText() {
  const host = document.createElement('div');
  document.body.appendChild(host);
  const root = createRoot(host);
  await act(async () =>
    root.render(<PlaylistManager lang="en" ownerName={null} onClose={() => {}} onPlay={() => {}} />)
  );
  await flush();
  const open = document.querySelector<HTMLButtonElement>('button[aria-label="Import a playlist"]')!;
  await act(async () => open.click());
  await flush();
  const text = document.querySelector('.pm-import-account')?.textContent ?? '';
  act(() => root.unmount());
  host.remove();
  return text;
}

describe('spotify connection in the import dialog', () => {
  it('says the saved connection is unreadable instead of only offering to connect', async () => {
    load.mockRejectedValueOnce('CryptUnprotectData failed');
    await initSpotifyToken();
    expect(await importDialogText()).toContain(
      "Couldn't read the saved Spotify connection (CryptUnprotectData failed)"
    );

    load.mockResolvedValueOnce(null);
    await initSpotifyToken();
    expect(await importDialogText()).not.toContain("Couldn't read");
  });
});
