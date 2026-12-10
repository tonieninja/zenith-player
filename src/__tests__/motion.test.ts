import { afterEach, describe, expect, it, vi } from 'vitest';

const load = async (reduce: boolean | null) => {
  vi.resetModules();
  vi.stubGlobal(
    'matchMedia',
    reduce === null ? undefined : (q: string) => ({ matches: reduce && q.includes('reduce') })
  );
  return import('../utils/motion');
};

describe('reduced motion', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('scrolls without animation when the system asks for less motion', async () => {
    const m = await load(true);
    expect(m.reducedMotion()).toBe(true);
    expect(m.scrollBehavior()).toBe('auto');
  });

  it('keeps smooth scrolling otherwise, also where matchMedia is missing', async () => {
    expect((await load(false)).scrollBehavior()).toBe('smooth');
    expect((await load(null)).scrollBehavior()).toBe('smooth');
  });
});
