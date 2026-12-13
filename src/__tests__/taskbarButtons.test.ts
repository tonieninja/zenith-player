import { beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn(async (_cmd: string, _args?: unknown): Promise<unknown> => undefined);
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...a: unknown[]) => invoke(...(a as [string])),
}));

const { taskbarButtonsPlugin: p } = await import('../plugins/taskbarButtons');

const progressCalls = () =>
  invoke.mock.calls.filter(([c]) => c === 'thumbbar_progress').map(([, a]) => a);

describe('taskbar buttons', () => {
  beforeEach(() => {
    p.onDisable?.();
    invoke.mockClear();
  });

  it('shows the buttons and hides them with the plugin', () => {
    p.onEnable?.();
    p.onDisable?.();
    expect(invoke.mock.calls).toEqual([
      ['thumbbar_update', { on: true, playing: false }],
      ['thumbbar_update', { on: false, playing: false }],
    ]);
  });

  it('pushes progress once per whole second and clears it when nothing is playing', () => {
    p.onEnable?.();
    p.onProgress?.(10.2, 200.4);
    p.onProgress?.(10.7, 200.4);
    p.onProgress?.(11.1, 200.4);
    p.onProgress?.(250, 200.4);
    p.onProgress?.(5, Number.NaN);
    p.onTrackChange?.(null, 'a');
    expect(progressCalls()).toEqual([
      { done: 10, total: 200 },
      { done: 11, total: 200 },
      { done: 200, total: 200 },
      { done: 0, total: 0 },
    ]);
  });

  it('resends progress after the plugin is turned back on', () => {
    p.onEnable?.();
    p.onProgress?.(3, 100);
    p.onDisable?.();
    p.onEnable?.();
    p.onProgress?.(3, 100);
    expect(progressCalls()).toEqual([
      { done: 3, total: 100 },
      { done: 3, total: 100 },
    ]);
  });
});
