import { afterEach, expect, it, vi } from 'vitest';

const invoke = vi.fn(async (_cmd: string) => undefined);
vi.mock('@tauri-apps/api/core', () => ({ invoke: (cmd: string) => invoke(cmd) }));

const { SNAP_HOVER_MS, snapHoverEnd, snapHoverStart } = await import('../utils/snapLayouts');
const WIN = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)';

afterEach(() => {
  snapHoverEnd();
  invoke.mockClear();
  vi.useRealTimers();
});

it('asks for Snap Layouts only after the pointer rests on the button', () => {
  vi.useFakeTimers();
  snapHoverStart(WIN);
  vi.advanceTimersByTime(SNAP_HOVER_MS - 1);
  snapHoverEnd();
  vi.advanceTimersByTime(SNAP_HOVER_MS);
  expect(invoke).not.toHaveBeenCalled();
  snapHoverStart(WIN);
  vi.advanceTimersByTime(SNAP_HOVER_MS);
  expect(invoke).toHaveBeenCalledExactlyOnceWith('snap_layouts');
});

it('does nothing outside Windows', () => {
  vi.useFakeTimers();
  snapHoverStart('Mozilla/5.0 (X11; Linux x86_64)');
  vi.advanceTimersByTime(SNAP_HOVER_MS * 2);
  expect(invoke).not.toHaveBeenCalled();
});
