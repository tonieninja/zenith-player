import { beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));

import { headlessToggleLike } from '../utils/headlessFeed';

const track = { id: 'abcdefghijk', type: 'track' as const, title: 'T', artist: 'A', cover: '' };

describe('like from the mini player without the main window', () => {
  beforeEach(() => {
    localStorage.clear();
    invoke.mockReset();
  });

  it('puts the old favorites back and fails when the file is not saved', async () => {
    const before = JSON.stringify([{ ...track, id: 'zzzzzzzzzzz' }]);
    localStorage.setItem('zenith_saved_tracks', before);
    invoke.mockImplementation((cmd: string) =>
      cmd === 'favorites_save' ? Promise.reject(new Error('disk full')) : Promise.resolve()
    );
    await expect(headlessToggleLike(track, true)).rejects.toThrow('disk full');
    expect(localStorage.getItem('zenith_saved_tracks')).toBe(before);
    expect(invoke).not.toHaveBeenCalledWith('db_rate', expect.anything());
  });

  it('removes the key it created when there were no favorites before', async () => {
    invoke.mockImplementation((cmd: string) =>
      cmd === 'favorites_save' ? Promise.reject(new Error('disk full')) : Promise.resolve()
    );
    await expect(headlessToggleLike(track, true)).rejects.toThrow();
    expect(localStorage.getItem('zenith_saved_tracks')).toBeNull();
  });
});
