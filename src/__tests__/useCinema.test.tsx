import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest';
import { useCinema } from '../hooks/useCinema';

const win = vi.hoisted(() => ({
  full: false,
  resized: () => undefined as void,
  set: vi.fn(),
}));
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({
    setFullscreen: async (on: boolean) => {
      win.set(on);
      win.full = on;
    },
    isFullscreen: async () => win.full,
    onResized: async (cb: () => void) => {
      win.resized = cb;
      return () => undefined;
    },
  }),
}));

beforeEach(() => {
  vi.useFakeTimers();
  win.full = false;
  win.set.mockClear();
});
beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});
afterEach(() => {
  act(() => root.unmount());
  vi.useRealTimers();
});

let root: Root;
let cinema: ReturnType<typeof useCinema>;
function Probe({ player }: { player: boolean }) {
  cinema = useCinema(player);
  return null;
}
const show = (player: boolean) => act(async () => root.render(<Probe player={player} />));
const open = async () => {
  root = createRoot(document.createElement('div'));
  await show(true);
  await act(async () => cinema.setCinema(true));
};
const resize = (full: boolean) =>
  act(async () => {
    win.full = full;
    win.resized();
  });

it('leaves the full screen together with the player view', async () => {
  await open();
  expect(win.set).toHaveBeenLastCalledWith(true);
  await show(false);
  expect(win.set).toHaveBeenLastCalledWith(false);
  expect(cinema.on).toBe(false);
});

it('notices when the system closes the full screen, but not the resizes while it opens', async () => {
  await open();
  await resize(false);
  expect(cinema.on).toBe(true);
  await resize(true);
  await resize(false);
  expect(cinema.on).toBe(false);
});

it('hides the bar when the mouse rests and brings it back on a move', async () => {
  await open();
  act(() => void vi.advanceTimersByTime(3100));
  expect(cinema.idle).toBe(true);
  act(() => void window.dispatchEvent(new Event('pointermove')));
  expect(cinema.idle).toBe(false);
  const menu = document.body.appendChild(document.createElement('div'));
  menu.className = 'zen-popover open';
  act(() => void vi.advanceTimersByTime(3100));
  expect(cinema.idle).toBe(false);
  menu.remove();
  act(() => void vi.advanceTimersByTime(3100));
  expect(cinema.idle).toBe(true);
});
