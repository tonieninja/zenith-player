// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';

const load = vi.fn();
vi.mock('@tauri-apps/plugin-http', () => ({ fetch: vi.fn() }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn(async () => {}) }));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async (cmd: string) => (cmd === 'spotify_token_load' ? load() : null)),
}));

import { initSpotifyToken, isSpotifyConnected, spotifyTokenUnreadable } from '../api/spotify';

describe('saved spotify connection', () => {
  afterEach(() => vi.useRealTimers());

  it('an unreadable file is reported, not shown as never connected, and read again later', async () => {
    vi.useFakeTimers();
    load.mockRejectedValueOnce('decrypt failed');
    await initSpotifyToken();
    expect(isSpotifyConnected()).toBe(false);
    expect(spotifyTokenUnreadable()).toBe('decrypt failed');

    load.mockResolvedValueOnce(JSON.stringify({ access: 'a', refresh: 'r', expires: 1 }));
    await vi.advanceTimersByTimeAsync(3000);
    expect(isSpotifyConnected()).toBe(true);
    expect(spotifyTokenUnreadable()).toBeNull();
  });
});
