import { act } from 'react';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import en from '../i18n/locales/en.json';

const invoke = vi.fn(async (cmd: string, _args?: Record<string, unknown>): Promise<unknown> =>
  cmd === 'ui_texts' ? en : null
);
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args?: Record<string, unknown>) => invoke(cmd, args),
}));
const handlers = new Map<string, (e: { payload: unknown }) => void>();
vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(async () => {}),
  emitTo: vi.fn(async () => {}),
  listen: vi.fn(async (name: string, cb: (e: { payload: unknown }) => void) => {
    handlers.set(name, cb);
    return () => {};
  }),
}));
vi.mock('@tauri-apps/api/webviewWindow', () => ({
  WebviewWindow: { getByLabel: vi.fn(async () => null) },
}));

const work = { position: { x: 0, y: 0 }, size: { width: 1920, height: 1040 } };
let pos = { x: 1478, y: 900 };
let size = { width: 418, height: 104 };
vi.mock('@tauri-apps/api/window', () => {
  class Point {
    constructor(
      public x: number,
      public y: number
    ) {}
  }
  class Size {
    constructor(
      public width: number,
      public height: number
    ) {}
  }
  return {
    PhysicalPosition: Point,
    PhysicalSize: Size,
    currentMonitor: async () => ({ workArea: work }),
    getCurrentWindow: () => ({
      label: 'mini-player',
      outerPosition: async () => pos,
      outerSize: async () => size,
      setSize: async (s: typeof size) => {
        size = { width: s.width, height: s.height };
        Object.assign(window, { innerWidth: s.width, innerHeight: s.height });
      },
      setPosition: async (p: typeof pos) => void (pos = { x: p.x, y: p.y }),
      startDragging: async () => {},
    }),
  };
});

const settle = () => act(async () => void (await new Promise((r) => setTimeout(r, 20))));
const button = (label: string) =>
  document.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`)!;
const slider = () => document.querySelector<HTMLInputElement>('.mini-volume input')!;
const sent = () =>
  invoke.mock.calls.filter(([cmd]) => cmd === 'aux_emit').map(([, a]) => a!.payload);
const song = {
  title: 'Song',
  artist: 'Band',
  trackId: 'aaaaaaaaaaa',
  coverUrl: 'http://127.0.0.1/small.jpg',
  coverLarge: 'http://127.0.0.1/large.jpg',
  progress: 10,
  duration: 200,
  isPlaying: false,
};
const push = (volume: number) =>
  act(async () => handlers.get('zenith-mini-state')!({ payload: { ...song, volume } }));

beforeAll(async () => {
  Object.assign(window, { innerWidth: 418, innerHeight: 104 });
  document.body.innerHTML = '<div id="root"></div>';
  await act(async () => void (await import('../mini/main')));
  await settle();
});
beforeEach(async () => {
  await push(0.5);
  invoke.mockClear();
});

describe('mini player window', () => {
  it('brings the main window back and closes itself', async () => {
    await act(async () => button('Show Zenith').click());
    expect(sent()).toEqual(['open-main']);
    await act(async () => button(en.winClose).click());
    expect(invoke).toHaveBeenCalledWith('close_window', { label: 'mini-player' });
  });

  it('turns the volume with the wheel and does not let a late echo undo it', async () => {
    const root = document.querySelector('.mini-root')!;
    const up = () =>
      act(async () => {
        root.dispatchEvent(new WheelEvent('wheel', { deltaY: -100, bubbles: true }));
      });
    await up();
    await push(0.5);
    await up();
    expect(sent()).toEqual(['volume:0.520', 'volume:0.540']);
    expect(slider().value).toBe('0.54');

    await act(async () => button(en.mute).click());
    await push(0);
    expect(sent().at(-1)).toBe('mute');
    expect(slider().value).toBe('0');
    expect(button(en.unmute)).toBeTruthy();
  });

  it('grows into a square inside the screen and returns to the same place', async () => {
    const cover = () => document.querySelector<HTMLImageElement>('.mini-cover')!.src;
    expect(cover()).toBe(song.coverUrl);
    await act(async () => button(en.miniCard).click());
    await settle();
    expect({ ...pos, ...size }).toEqual({ x: 1608, y: 752, width: 288, height: 288 });
    expect(cover()).toBe(song.coverLarge);
    await act(async () => button(en.miniCard).click());
    await settle();
    expect({ ...pos, ...size }).toEqual({ x: 1478, y: 900, width: 418, height: 104 });
  });
});
