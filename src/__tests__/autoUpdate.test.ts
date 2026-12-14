import { beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...a: unknown[]) => invoke(...a),
  Channel: class {},
}));
const fetchMock = vi.fn();
vi.mock('@tauri-apps/plugin-http', () => ({ fetch: (...a: unknown[]) => fetchMock(...a) }));
const steps: string[] = [];
const step = (name: string) => async () => void steps.push(name);
vi.mock('@tauri-apps/plugin-updater', () => ({
  Update: class {
    download = step('download');
    install = step('install');
  },
}));
vi.mock('@tauri-apps/plugin-process', () => ({ relaunch: step('relaunch') }));

const {
  betaUpdates,
  checkGithubUpdate,
  checkSignedUpdate,
  installPendingUpdate,
  setAutoInstall,
  stageUpdateSilently,
} = await import('../utils/appUpdate');

describe('silent updates', () => {
  beforeEach(() => {
    invoke.mockReset().mockResolvedValue(undefined);
    localStorage.clear();
  });

  it('stays out of the way when turned off and drops what was already downloaded', async () => {
    setAutoInstall(false);
    expect(await stageUpdateSilently()).toBeNull();
    expect(invoke).toHaveBeenCalledWith('auto_update_forget');
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it('saves the session between the download and an installer that ends the process', async () => {
    invoke.mockImplementation(async (cmd) => cmd === 'update_check' && { version: '5.0.0' });
    await checkSignedUpdate('4.0.0');
    await installPendingUpdate(undefined, step('save'));
    expect(steps).toEqual(['download', 'save', 'install', 'relaunch']);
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

describe('beta channel', () => {
  beforeEach(() => {
    invoke.mockReset().mockResolvedValue({ checked: true, version: '5.0.0-rc.1', notes: null });
    betaUpdates.set(true);
  });

  it('drops a downloaded beta as soon as the channel is turned off', async () => {
    await stageUpdateSilently();
    expect(invoke).toHaveBeenLastCalledWith('auto_update_prepare', { beta: true });
    betaUpdates.reset();
    expect(invoke).toHaveBeenLastCalledWith('auto_update_forget');
    invoke.mockClear();
    await stageUpdateSilently();
    expect(invoke).toHaveBeenLastCalledWith('auto_update_prepare', { beta: false });
  });

  it('keeps a downloaded finished version when the channel is turned off', async () => {
    invoke.mockResolvedValue({ checked: true, version: '5.0.0', notes: null });
    await stageUpdateSilently();
    invoke.mockClear();
    betaUpdates.set(false);
    expect(invoke).not.toHaveBeenCalled();
  });

  it('falls back to finished releases while there is no beta file', async () => {
    fetchMock.mockReset();
    fetchMock.mockResolvedValueOnce({ ok: false, status: 404 }).mockResolvedValueOnce({
      ok: true,
      status: 200,
      text: () => Promise.resolve(JSON.stringify({ tag_name: 'v4.10.2' })),
    });
    expect(await checkGithubUpdate('4.10.2')).toEqual({ status: 'current', tag: 'v4.10.2' });
    expect(fetchMock.mock.calls[1][0]).toContain('/releases/latest');
  });

  it('links to the beta release when Zenith cannot install it itself', async () => {
    fetchMock.mockResolvedValue({
      ok: true,
      status: 200,
      text: async () => '{"version":"5.0.0-rc.1"}',
    });
    const url = 'https://github.com/tonieninja/zenith-player/releases/tag/v5.0.0-rc.1';
    expect(await checkGithubUpdate('4.9.0')).toEqual({ status: 'newer', tag: 'v5.0.0-rc.1', url });
    expect(fetchMock.mock.calls[0][0]).toContain('/beta/latest.json');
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
