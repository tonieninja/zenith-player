import { beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...a: unknown[]) => invoke(...a),
  Channel: class {},
}));
vi.mock('@tauri-apps/plugin-http', () => ({ fetch: vi.fn() }));

const { installPendingUpdate, setAutoInstall, stageUpdateSilently } =
  await import('../utils/appUpdate');

describe('silent updates', () => {
  beforeEach(() => {
    invoke.mockReset().mockResolvedValue(undefined);
    localStorage.clear();
  });

  it('stays out of the way when turned off and drops what was already downloaded', async () => {
    setAutoInstall(false);
    expect(await stageUpdateSilently()).toBeNull();
    expect(invoke).toHaveBeenCalledWith('auto_update_forget');
    expect(invoke).not.toHaveBeenCalledWith('auto_update_prepare');
  });

  it('announces a downloaded version once and restarts instead of downloading again', async () => {
    invoke.mockResolvedValue('5.0.0');
    expect(await stageUpdateSilently()).toEqual({ version: '5.0.0', fresh: true });
    expect(await stageUpdateSilently()).toEqual({ version: '5.0.0', fresh: false });
    await installPendingUpdate();
    expect(invoke).toHaveBeenLastCalledWith('auto_update_restart');
  });

  it('falls back to the manual flow when the package cannot update silently', async () => {
    invoke.mockResolvedValue(null);
    expect(await stageUpdateSilently()).toBeNull();
  });
});
