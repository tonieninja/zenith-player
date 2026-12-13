// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';

const invoke = vi.fn(async (_cmd: string, _args?: unknown) => undefined);
const handlers = new Map<string, (e: { payload: string }) => void>();
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args?: unknown) => invoke(cmd, args),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (name: string, cb: (e: { payload: string }) => void) => {
    handlers.set(name, cb);
    return () => handlers.delete(name);
  }),
}));
vi.mock('../utils/coverTheme', () => ({ coverLedColor: async () => null }));

const { dualSensePlugin, padNeedsWindow } = await import('../plugins/dualSense');

describe('DualSense without HID', () => {
  it('polls the Gamepad API only while a pad is connected and asks Rust to look for it', async () => {
    let pads: (Gamepad | null)[] = [null];
    Object.defineProperty(navigator, 'getGamepads', { value: () => pads, configurable: true });
    await dualSensePlugin.onEnable?.();
    handlers.get('zenith-dualsense-status')?.({ payload: 'not-found' });
    expect(padNeedsWindow()).toBe(false);

    pads = [{ id: 'DualSense Wireless Controller', buttons: [] } as unknown as Gamepad];
    window.dispatchEvent(new Event('gamepadconnected'));
    expect(padNeedsWindow()).toBe(true);
    expect(invoke).toHaveBeenCalledWith('dualsense_rescan', undefined);

    pads = [null];
    window.dispatchEvent(new Event('gamepaddisconnected'));
    expect(padNeedsWindow()).toBe(false);
    await dualSensePlugin.onDisable?.();
  });
});
