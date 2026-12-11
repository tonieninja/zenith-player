import { afterEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn(async (_cmd: string, _args?: unknown): Promise<unknown> => null);
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args?: unknown) => invoke(cmd, args),
}));
vi.mock('../audio/engine', () => ({ isNativeAudio: () => true }));

import { readDuckMeter, startDuckMonitor, stopDuckMonitor } from '../plugins/duckOnVoice';

const noop = () => {};

describe('voice ducking meter on the native engine', () => {
  afterEach(() => {
    stopDuckMonitor();
    invoke.mockReset();
  });

  it('says the mic is missing when Rust could not open it', async () => {
    invoke.mockImplementation(async (cmd) => {
      if (cmd === 'zaudio_duck') throw 'no microphone';
      return [0.3, false];
    });
    startDuckMonitor(() => 1, noop);
    expect(await readDuckMeter()).toEqual({ level: 0, ducking: false, noMic: true });
  });

  it('says the mic is missing when it disappears while listening', async () => {
    invoke.mockImplementation(async (cmd) => {
      if (cmd === 'zaudio_duck_meter') throw 'no microphone';
      return null;
    });
    startDuckMonitor(() => 1, noop);
    expect((await readDuckMeter())?.noMic).toBe(true);
  });

  it('shows the live level while the mic works and nothing once the plugin is off', async () => {
    invoke.mockImplementation(async (cmd) => (cmd === 'zaudio_duck_meter' ? [0.05, true] : null));
    startDuckMonitor(() => 1, noop);
    expect(await readDuckMeter()).toEqual({ level: 0.05, ducking: true });
    stopDuckMonitor();
    expect(await readDuckMeter()).toBeNull();
  });
});
