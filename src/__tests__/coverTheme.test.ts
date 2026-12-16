// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { applyCoverTheme, mainColor, resetCoverTheme, vividColor } from '../utils/coverTheme';

describe('vividColor', () => {
  it('keeps the hue and pushes it to full brightness', () => {
    expect(vividColor([120, 60, 60])).toEqual([255, 51, 51]);
    expect(vividColor([20, 60, 120])).toEqual([42, 127, 255]);
  });

  it('gives up on grey covers', () => {
    expect(vividColor([128, 128, 128])).toBeNull();
    expect(vividColor([0, 0, 0])).toBeNull();
  });

  it('leaves already saturated colours alone', () => {
    expect(vividColor([0, 255, 0])).toEqual([0, 255, 0]);
  });
});

describe('mainColor', () => {
  const cover = (...px: [number, number, number, number][]) =>
    px.flatMap(([n, r, g, b]) => Array.from({ length: n }, () => [r, g, b, 255]).flat());

  it('takes the strongest color instead of the mean of all of them', () => {
    expect(mainColor(cover([600, 200, 30, 30], [400, 30, 160, 40]))).toEqual([200, 30, 30]);
  });

  it('keeps a hue that lies on the edge of two bins together', () => {
    const [r, g] = mainColor(cover([300, 200, 48, 0], [300, 200, 52, 0], [400, 0, 0, 200]))!;
    expect(r).toBe(200);
    expect(g).toBeCloseTo(50, 0);
  });

  it('finds no color on a grey cover with a few stray pixels', () => {
    expect(mainColor(cover([1000, 120, 120, 120], [5, 255, 0, 0]))).toBeNull();
  });
});

describe('cover glow', () => {
  const root = document.documentElement;
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    root.classList.remove('has-cover-theme');
    root.removeAttribute('style');
  });

  it('a cover that loads after the glow is turned off changes nothing', async () => {
    const images: { onload?: () => void }[] = [];
    vi.stubGlobal(
      'Image',
      class {
        onload?: () => void;
        constructor() {
          images.push(this);
        }
      }
    );
    const red = new Uint8ClampedArray(32 * 32 * 4).map((_, i) => [200, 40, 40, 255][i % 4]);
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({
      drawImage: () => undefined,
      getImageData: () => ({ data: red }),
    } as unknown as CanvasRenderingContext2D);
    const theme = document.head.appendChild(document.createElement('style'));
    theme.textContent = ':root { --bg: 10 11 16; }';
    const bg = () => getComputedStyle(root).getPropertyValue('--bg').trim();
    const on = { glow: true, tint: true };
    const first = applyCoverTheme('https://example.com/a.jpg', on);
    images[0].onload?.();
    await first;
    expect(root.classList.contains('has-cover-theme')).toBe(true);
    expect(bg()).toBe('29 7 7');
    const second = applyCoverTheme('https://example.com/b.jpg', on);
    resetCoverTheme();
    images[1].onload?.();
    await second;
    expect(root.classList.contains('has-cover-theme')).toBe(false);
    expect(bg()).toBe('10 11 16');
  });
});
