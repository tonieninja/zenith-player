import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }));
vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(async () => {}),
  emitTo: vi.fn(async () => {}),
  listen: vi.fn(async () => () => {}),
}));
vi.mock('@tauri-apps/plugin-http', () => ({ fetch: vi.fn() }));

import { getRememberLogin, setRememberLogin } from '../api/youtube';
import {
  loadPersistedQueue,
  savePersistedProgress,
  savePersistedQueue,
} from '../plugins/queuePersist';
import { ALL_PLUGINS, pluginManager } from '../plugins';

const track = (id: string) => ({
  id,
  type: 'track' as const,
  title: id,
  artist: 'A',
  cover: '',
});

beforeEach(() => localStorage.clear());

describe('session persistence', () => {
  it('remembers the login preference', () => {
    expect(getRememberLogin()).toBe(true);
    setRememberLogin(false);
    expect(getRememberLogin()).toBe(false);
    setRememberLogin(true);
    expect(getRememberLogin()).toBe(true);
  });

  it('restores a persisted queue across reloads', () => {
    savePersistedQueue([track('1'), track('2'), track('3')], 1, 'mix', 42, true);
    const restored = loadPersistedQueue()!;
    expect(restored.index).toBe(1);
    expect(restored.queue.map((t) => t.id)).toEqual(['1', '2', '3']);
    expect(restored.progress).toBe(42);
    expect(restored.wasPlaying).toBe(true);
  });

  it('restores the latest position saved without rewriting the whole queue', () => {
    vi.useFakeTimers();
    try {
      vi.setSystemTime(1000);
      savePersistedQueue([track('1'), track('2')], 1, 'mix', 10, true);
      vi.setSystemTime(2000);
      savePersistedProgress('1', 99, true);
      expect(loadPersistedQueue()!.progress).toBe(10);
      savePersistedProgress('2', 55, true);
      expect(loadPersistedQueue()!.progress).toBe(55);
      vi.setSystemTime(3000);
      savePersistedQueue([track('1'), track('2')], 1, 'mix', 70, false);
      const restored = loadPersistedQueue()!;
      expect(restored.progress).toBe(70);
      expect(restored.wasPlaying).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });

  it('keeps a track duration so the player can show it before playback starts', () => {
    savePersistedQueue(
      [
        {
          id: 'abcabcabcab',
          type: 'track',
          title: 'Get Lucky',
          artist: 'Daft Punk',
          cover: '',
          durationSec: 248,
        },
      ],
      0,
      'Home',
      9,
      false
    );
    const restored = loadPersistedQueue()!;
    expect(restored.progress).toBe(9);
    expect(restored.queue[0].durationSec).toBe(248);
  });
});

describe('plugin defaults / offline', () => {
  it('remember-session and global hotkeys exist', () => {
    const ids = ALL_PLUGINS.map((p) => p.id);
    expect(ids).toContain('remember-session');
    expect(ids).toContain('global-hotkeys');
  });

  // świeże moduły to jak start aplikacji: w pamięci nie zostaje nic, liczy się tylko zapis
  const restart = async () => {
    vi.resetModules();
    return {
      ...(await import('../plugins')),
      ...(await import('../plugins/queuePersist')),
      ...(await import('../api/youtube')),
    };
  };

  it('a restart brings back plugins, the queue and the login choice', async () => {
    const id = 'webhook';
    pluginManager.reloadFromStorage();
    pluginManager.setEnabled(id, true);
    savePersistedQueue([track('1'), track('2')], 1, 'mix', 42, true);
    setRememberLogin(false);
    const app = await restart();
    expect(app.pluginManager).not.toBe(pluginManager);
    expect(app.pluginManager.isEnabled(id)).toBe(true);
    expect(app.loadPersistedQueue()).toMatchObject({ index: 1, progress: 42, wasPlaying: true });
    expect(app.getRememberLogin()).toBe(false);
    app.pluginManager.setEnabled(id, false);
    expect((await restart()).pluginManager.isEnabled(id)).toBe(false);
  });
});
