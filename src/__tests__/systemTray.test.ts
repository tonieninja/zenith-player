import { describe, expect, it, vi } from 'vitest';

const invokeMock = vi.fn(async (_cmd: string, _args: unknown) => true);
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args: unknown) => invokeMock(cmd, args),
}));

import { TRAY_CLOSE_ASKED, syncCloseToTray } from '../plugins/systemTray';

describe('close to tray', () => {
  it('asks on the first close until the question was answered', async () => {
    localStorage.removeItem(TRAY_CLOSE_ASKED);
    await syncCloseToTray(true);
    localStorage.setItem(TRAY_CLOSE_ASKED, '1');
    await syncCloseToTray(true);
    expect(invokeMock.mock.calls.map((c) => c[1])).toEqual([
      { enabled: true, ask: true },
      { enabled: true, ask: false },
    ]);
  });
});
