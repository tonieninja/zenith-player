// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';

const setSize = vi.fn(async (_size: { width: number; height: number }) => {});
vi.mock('@tauri-apps/api/window', () => ({
  cursorPosition: async () => ({ x: 0, y: 0 }),
  getCurrentWindow: () => ({
    setSize: (s: { width: number; height: number }) => setSize(s),
    innerPosition: async () => ({ x: 0, y: 0 }),
    onMoved: async () => () => {},
    onScaleChanged: async () => () => {},
    setIgnoreCursorEvents: async () => {},
  }),
}));
vi.mock('@tauri-apps/api/dpi', () => ({
  PhysicalSize: class PhysicalSize {
    constructor(
      public width: number,
      public height: number
    ) {}
  },
}));

import {
  attachOverlayWindowFit,
  cursorHitsOverlayPanel,
  overlayWindowSize,
  pointInRoundedRect,
} from '../overlay/windowFit';

describe('overlay window fit', () => {
  it('asks for real pixels, so a bigger system text size does not cut the panel', async () => {
    vi.stubGlobal('devicePixelRatio', 1.5);
    vi.stubGlobal(
      'ResizeObserver',
      class {
        observe() {}
        disconnect() {}
      }
    );
    const panel = document.createElement('div');
    panel.getBoundingClientRect = () => ({ width: 600, height: 200 }) as DOMRect;
    const detach = attachOverlayWindowFit(panel);
    await vi.waitFor(() => expect(setSize).toHaveBeenCalled());
    detach();
    vi.unstubAllGlobals();
    const { width, height } = setSize.mock.calls[0][0];
    expect([width, height]).toEqual([Math.round(window.innerWidth * 1.5), 300]);
  });

  it('sizes the native window to the visible panel, with a small floor', () => {
    expect(overlayWindowSize({ width: 520.4, height: 140.2 })).toEqual({
      width: 521,
      height: 141,
    });
    expect(overlayWindowSize({ width: 100, height: 40 })).toEqual({
      width: 420,
      height: 96,
    });
  });

  it('keeps the bottom edge by adding the frame padding and keeps the window width', () => {
    expect(
      overlayWindowSize({ width: 624, height: 150 }, { width: 640, padX: 16, padY: 16 })
    ).toEqual({ width: 640, height: 166 });
  });

  it('treats the empty corners of the rounded panel as outside', () => {
    expect(pointInRoundedRect(0, 0, 0, 0, 200, 100, 20)).toBe(false);
    expect(pointInRoundedRect(20, 20, 0, 0, 200, 100, 20)).toBe(true);
    expect(pointInRoundedRect(100, 50, 0, 0, 200, 100, 20)).toBe(true);
    expect(pointInRoundedRect(199, 1, 0, 0, 200, 100, 20)).toBe(false);
  });

  it('maps a desktop cursor into the overlay panel in logical pixels', () => {
    const panel = { left: 0, top: 0, right: 400, bottom: 140 };
    expect(
      cursorHitsOverlayPanel(
        { x: 100 + 200 * 1.5, y: 200 + 70 * 1.5 },
        { x: 100, y: 200 },
        1.5,
        panel
      )
    ).toBe(true);
    expect(
      cursorHitsOverlayPanel({ x: 100 + 2 * 1.5, y: 200 + 2 * 1.5 }, { x: 100, y: 200 }, 1.5, panel)
    ).toBe(false);
    expect(cursorHitsOverlayPanel({ x: 0, y: 0 }, { x: 100, y: 200 }, 1.5, panel)).toBe(false);
  });
});
