import { beforeEach, expect, it, vi } from 'vitest';

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn(async () => undefined) }));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

import { getQuality, resetQuality, setQuality } from '../audio/quality';

beforeEach(() => {
  localStorage.clear();
  invoke.mockClear();
});

it('tells the engine all three choices at once and ignores broken values', () => {
  localStorage.setItem('zenith_quality_file', 'ultra');
  setQuality('metered', 'low');
  expect(invoke).toHaveBeenLastCalledWith('quality_set', {
    prefs: { stream: 'auto', metered: 'low', file: 'auto' },
  });
  expect(getQuality('metered')).toBe('low');
  resetQuality();
  expect(getQuality('metered')).toBe('auto');
  expect(invoke).toHaveBeenLastCalledWith('quality_set', {
    prefs: { stream: 'auto', metered: 'auto', file: 'auto' },
  });
});
