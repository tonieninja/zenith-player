import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { slideEase, steppedEase } from '../utils/steppedEase';
import { SyncedLyricsRail } from '../components/SyncedLyricsRail';

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  document.body.innerHTML = '';
});

const points = (ease: string) =>
  ease
    .slice('linear('.length, -1)
    .split(', ')
    .map((p) => {
      const [v, at] = p.split(' ');
      return { v: Number(v), at: parseFloat(at) };
    });

const valueAt = (ease: string, pct: number) =>
  points(ease)
    .filter((p) => p.at <= pct)
    .at(-1)!.v;

describe('stepped slide easing', () => {
  it('changes the value at most 60 times a second', () => {
    for (const ms of [120, 125, 520, 600, 1000]) {
      const pts = points(steppedEase(ms));
      const changes = pts.filter((p, i) => i > 0 && p.v !== pts[i - 1].v).length;
      const steps = (pts.length - 2) / 2;
      expect(changes / (ms / 1000)).toBeLessThanOrEqual(60);
      expect(steps / (ms / 1000)).toBeGreaterThan(55);
    }
  });

  it('runs from 0 to 1 along the ease-out curve without going back', () => {
    const ease = steppedEase(600);
    const pts = points(ease);
    expect(pts[0]).toEqual({ v: 0, at: 0 });
    expect(pts.at(-1)).toEqual({ v: 1, at: 100 });
    pts.slice(1).forEach((p, i) => {
      expect(p.v).toBeGreaterThanOrEqual(pts[i].v);
      expect(p.at).toBeGreaterThanOrEqual(pts[i].at);
    });
    expect(valueAt(ease, 50)).toBeCloseTo(1 - 0.5 ** 5, 2);
  });

  it('keeps the plain curve where linear() is unknown', () => {
    vi.stubGlobal('CSS', { supports: () => false });
    expect(slideEase(600)).toBeUndefined();
    vi.stubGlobal('CSS', { supports: (_: string, v: string) => v === 'linear(0, 1)' });
    expect(slideEase(600)).toBe(steppedEase(600));
  });

  it('drives the lyrics rail transitions and scroll glide', () => {
    vi.stubGlobal('CSS', { supports: () => true });
    vi.stubGlobal(
      'DOMMatrixReadOnly',
      class {
        m42 = 0;
      }
    );
    const animate = vi.fn(() => ({ cancel() {} }));
    const proto = HTMLElement.prototype as unknown as { animate: unknown; scrollTo: unknown };
    proto.animate = animate;
    proto.scrollTo = () => {};
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (
      this: HTMLElement
    ) {
      const top = this.classList.contains('is-active') ? 400 : 0;
      return { top, height: 40, left: 0, width: 300, right: 300, bottom: top + 40 } as DOMRect;
    });
    vi.spyOn(HTMLElement.prototype, 'scrollHeight', 'get').mockReturnValue(2000);
    const el = document.createElement('div');
    document.body.appendChild(el);
    const root = createRoot(el);
    const synced = Array.from({ length: 20 }, (_, i) => ({ time: i * 2, text: `made up ${i}` }));
    act(() => root.render(<SyncedLyricsRail synced={synced} idx={0} />));
    const rail = el.querySelector<HTMLElement>('.synced-lyrics-rail')!;
    expect(rail.style.getPropertyValue('--slide-ease')).toBe(steppedEase(600));
    animate.mockClear();
    act(() => root.render(<SyncedLyricsRail synced={synced} idx={8} />));
    expect(animate).toHaveBeenCalledWith(
      expect.anything(),
      expect.objectContaining({ easing: steppedEase(600) })
    );
    act(() => root.unmount());
  });
});
