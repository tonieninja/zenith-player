import { describe, expect, it, vi } from 'vitest';

const emit = vi.fn(async (_e: string, _p?: unknown) => {});
vi.mock('@tauri-apps/api/event', () => ({ emit: (...a: unknown[]) => emit(...(a as [string])) }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: async () => ['dbDisliked1'] }));

const { isDisliked, markDisliked, skipDislikedPlugin } = await import('../plugins/skipDisliked');

const info = (id: string) => ({
  id,
  title: 't',
  artist: 'a',
  duration: 1,
  position: 0,
  isPlaying: true,
});

const tick = () => new Promise((r) => setTimeout(r, 1));

describe('skip disliked songs', () => {
  it('skips what was disliked here or in the database, and stops after ten in a row', async () => {
    skipDislikedPlugin.onEnable?.();
    await vi.waitFor(() => expect(isDisliked('dbDisliked1')).toBe(true));
    markDisliked('fresh', true);
    skipDislikedPlugin.onTrackChange?.(info('fresh'), null);
    await tick();
    skipDislikedPlugin.onTrackChange?.(info('dbDisliked1'), null);
    expect(emit).toHaveBeenCalledTimes(2);
    await tick();

    markDisliked('fresh', false);
    skipDislikedPlugin.onTrackChange?.(info('fresh'), null);
    expect(emit).toHaveBeenCalledTimes(2);

    for (let i = 0; i < 12; i++) {
      markDisliked(`bad${i}`, true);
      skipDislikedPlugin.onTrackChange?.(info(`bad${i}`), null);
      await tick();
    }
    expect(emit).toHaveBeenCalledTimes(12);
  });
});
