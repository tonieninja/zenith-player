import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it, vi } from 'vitest';

const load = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async (cmd: string) => (cmd === 'spotify_token_load' ? load() : null)),
}));

import { initSpotifyToken } from '../api/spotify';
import { MoveMusic } from '../components/playlists/MoveMusic';

const flush = () => act(async () => void (await new Promise((r) => setTimeout(r, 0))));

async function importDialogText() {
  const host = document.createElement('div');
  document.body.appendChild(host);
  const root = createRoot(host);
  await act(async () => root.render(<MoveMusic lang="en" onClose={() => {}} />));
  await flush();
  await act(async () => document.querySelector<HTMLButtonElement>('.move-source')!.click());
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
