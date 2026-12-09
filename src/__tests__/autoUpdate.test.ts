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
    invoke.mockResolvedValue({ checked: true, version: '5.0.0', notes: '- new' });
    expect(await stageUpdateSilently()).toEqual({ version: '5.0.0', notes: '- new', fresh: true });
    expect(await stageUpdateSilently()).toEqual({ version: '5.0.0', notes: '- new', fresh: false });
    await installPendingUpdate();
    expect(invoke).toHaveBeenLastCalledWith('auto_update_restart');
  });

  it('falls back to the manual flow when the package cannot update silently', async () => {
    invoke.mockResolvedValue({ checked: false, version: null, notes: null });
    expect(await stageUpdateSilently()).toBeNull();
    invoke.mockRejectedValue('network');
    expect(await stageUpdateSilently()).toBeNull();
  });

  it('says there is nothing new so the window does not fetch latest.json a second time', async () => {
    invoke.mockResolvedValue({ checked: true, version: null, notes: null });
    expect(await stageUpdateSilently()).toBe('none');
  });
});

describe('update notes', () => {
  it('turns the changelog bullets into list items and caps them', async () => {
    const { updateNotes } = await import('../components/UpdateDialog');
    expect(updateNotes('- one\n\n* two\n  - three  ')).toEqual(['one', 'two', 'three']);
    expect(updateNotes(null)).toEqual([]);
    expect(updateNotes(Array.from({ length: 12 }, (_, i) => `- ${i}`).join('\n'))).toHaveLength(8);
  });
});
