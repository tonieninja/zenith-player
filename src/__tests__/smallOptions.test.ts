// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { readStartPage } from '../components/StartPageSetting';
import { syncKeepAwake } from '../utils/keepAwake';

describe('start page', () => {
  it('falls back to automatic for anything it does not know', () => {
    localStorage.setItem('zenith_start_page', 'player');
    expect(readStartPage()).toBe('auto');
    localStorage.setItem('zenith_start_page', 'library');
    expect(readStartPage()).toBe('library');
    localStorage.removeItem('zenith_start_page');
  });
});

describe('keep the screen on', () => {
  it('asks once while playing and lets go on pause', async () => {
    const release = vi.fn(async () => undefined);
    const sentinel = { release, addEventListener: vi.fn() };
    const request = vi.fn(async () => sentinel);
    Object.defineProperty(navigator, 'wakeLock', { value: { request }, configurable: true });

    syncKeepAwake(true, true);
    syncKeepAwake(true, true);
    await Promise.resolve();
    await Promise.resolve();
    expect(request).toHaveBeenCalledTimes(1);

    syncKeepAwake(true, false);
    expect(release).toHaveBeenCalledTimes(1);
    syncKeepAwake(false, true);
    expect(request).toHaveBeenCalledTimes(1);
    Reflect.deleteProperty(navigator, 'wakeLock');
  });
});

describe('effect presets', () => {
  it('names a preset only when speed, key and reverb all match it', async () => {
    const { presetOf } = await import('../plugins/playbackSpeed');
    expect(presetOf({ speed: 0.85, pitch: -3, reverb: 0.35 })).toBe('slowed');
    expect(presetOf({ speed: 1.25, pitch: 4, reverb: 0 })).toBe('nightcore');
    expect(presetOf({ speed: 1, pitch: 0, reverb: 0 })).toBe('normal');
    expect(presetOf({ speed: 0.85, pitch: -3, reverb: 0 })).toBe('custom');
  });
});
