import { describe, expect, it, vi } from 'vitest';

const invoke = vi.fn(async () => undefined);
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...(a as [])) }));

const { bindFx, setEqBands, setPeq } = await import('../plugins/equalizer');

describe('headphone profile', () => {
  it('reaches the engine only when it changes, and only with the equalizer on', () => {
    localStorage.clear();
    const fx = { setFx: vi.fn() };
    bindFx(fx, true, false);
    invoke.mockClear();
    const bands = [{ kind: 'peak' as const, freq: 1000, gain: 3, q: 1 }];
    setPeq({ name: 'HD 600', preamp: -3, bands });
    expect(invoke).toHaveBeenLastCalledWith('zaudio_set_peq', { bands, preamp: -3 });
    setEqBands(new Array(15).fill(1), 'custom');
    expect(invoke).toHaveBeenCalledTimes(1);
    bindFx(fx, false, false);
    expect(invoke).toHaveBeenLastCalledWith('zaudio_set_peq', { bands: [], preamp: 0 });
  });
});
