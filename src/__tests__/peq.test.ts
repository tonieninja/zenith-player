import { describe, expect, it, vi } from 'vitest';

const invoke = vi.fn(async () => undefined);
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...(a as [])) }));

const { PEQ_KEY, bindFx, getPeq, setEqBands, setPeq } = await import('../plugins/equalizer');

describe('headphone profile', () => {
  it('reaches the engine only when it changes, and only with the equalizer on', () => {
    localStorage.clear();
    const fx = { setFx: vi.fn() };
    bindFx(fx, true, false);
    invoke.mockClear();
    const bands = [{ kind: 'peak' as const, freq: 1000, gain: 3, q: 1 }];
    const profile = { name: 'HD 600', preamp: -3, bands };
    setPeq(profile);
    expect(fx.setFx.mock.lastCall?.[3]).toEqual(profile);
    expect(invoke).toHaveBeenLastCalledWith('zaudio_set_peq', { bands, preamp: -3 });
    setEqBands(new Array(15).fill(1), 'custom');
    expect(invoke).toHaveBeenCalledTimes(1);
    bindFx(fx, false, false);
    expect(fx.setFx.mock.lastCall?.[3]).toBeNull();
    expect(invoke).toHaveBeenLastCalledWith('zaudio_set_peq', { bands: [], preamp: 0 });
  });

  it('ignores a damaged profile from a backup', () => {
    const good = { kind: 'peak', freq: 1000, gain: 3, q: 1 };
    const save = (bands: unknown[], preamp: unknown = -3) =>
      localStorage.setItem(PEQ_KEY, JSON.stringify({ name: 'x', preamp, bands }));
    save([good]);
    expect(getPeq()?.bands).toHaveLength(1);
    for (const bad of [
      { ...good, q: 0 },
      { ...good, gain: null },
      { ...good, kind: 'notch' },
      null,
    ]) {
      save([good, bad]);
      expect(getPeq()).toBeNull();
    }
    save([good], 'loud');
    expect(getPeq()).toBeNull();
  });
});
