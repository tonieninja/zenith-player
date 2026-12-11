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

  it('sends the jump list labels with the buttons', () => {
    p.onEnable?.();
    const [cmd, args] = invoke.mock.calls[0] as [string, { jump: string[]; tips: string[] }];
    expect(cmd).toBe('thumbbar_update');
    expect(args.jump).toEqual(['Play / Pause', 'Next track', 'Previous track']);
    expect(args.tips).toHaveLength(5);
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
