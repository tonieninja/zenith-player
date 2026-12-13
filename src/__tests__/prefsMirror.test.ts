// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

describe('prefs mirror', () => {
  it('restores from the database and sends only changed keys', async () => {
    vi.useFakeTimers();
    localStorage.clear();
    localStorage.setItem('zenith_b', '2');
    localStorage.setItem('zenith_home_cache_v1', 'big');
    localStorage.setItem('zenith_spotify_token', 'secret');
    localStorage.setItem('zenith_romanized_v2', 'cache');
    invoke.mockImplementation(async (cmd: string) =>
      cmd === 'prefs_load' ? { zenith_a: '1', zenith_overlay_last: 'old' } : undefined
    );
    const { initPrefsMirror } = await import('../utils/prefsMirror');
    await initPrefsMirror();
    expect(localStorage.getItem('zenith_a')).toBe('1');
    expect(localStorage.getItem('zenith_romanized_v2')).toBeNull();
    await vi.advanceTimersByTimeAsync(1000);
    expect(invoke).toHaveBeenLastCalledWith('prefs_apply', {
      changes: { zenith_overlay_last: null, zenith_b: '2' },
    });

    localStorage.setItem('zenith_queue_pos', '{"id":"x"}');
    await vi.advanceTimersByTimeAsync(1500);
    expect(invoke).toHaveBeenCalledTimes(2);
    localStorage.setItem('zenith_lang', 'pl');
    localStorage.removeItem('zenith_b');
    localStorage.setItem('zenith_mxm_usertoken', 't');
    await vi.advanceTimersByTimeAsync(1000);
    expect(invoke).toHaveBeenLastCalledWith('prefs_apply', {
      changes: { zenith_queue_pos: '{"id":"x"}', zenith_lang: 'pl', zenith_b: null },
    });

    // zamykane okno: pozycja idzie od razu, a obietnica czeka na zapis w bazie
    let stored = () => {};
    invoke.mockImplementation(() => new Promise<void>((r) => (stored = r)));
    localStorage.setItem('zenith_queue_pos', '{"id":"y"}');
    const { flushPrefs } = await import('../utils/prefsMirror');
    let done = false;
    const saved = flushPrefs().then(() => (done = true));
    await vi.advanceTimersByTimeAsync(0);
    expect(invoke).toHaveBeenLastCalledWith('prefs_apply', {
      changes: { zenith_queue_pos: '{"id":"y"}' },
    });
    expect(done).toBe(false);
    stored();
    await saved;
    vi.useRealTimers();
  });
});
