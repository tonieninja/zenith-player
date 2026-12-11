import { beforeEach, describe, expect, it, vi } from 'vitest';

const invokeMock = vi.fn(async (_cmd: string, _args?: unknown) => undefined);
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args?: unknown) => invokeMock(cmd, args),
}));

const { setPrivate } = await import('../plugins/privateSession');
const { pluginManager } = await import('../plugins');
const { playLogSwitch } = await import('../utils/playLog');

const song = (id: string) => ({ id, type: 'track' as const, title: id, artist: 'a', cover: '' });

describe('private session', () => {
  beforeEach(() => {
    setPrivate(false, true);
    invokeMock.mockClear();
  });

  it('hides listen-reporting plugins without touching the saved choice, and keeps plays out of the history', () => {
    pluginManager.setEnabled('lastfm-scrobbler', true);
    pluginManager.setEnabled('sponsorblock', true);
    setPrivate(true);
    expect(invokeMock).toHaveBeenCalledWith('set_private_session', { on: true });
    expect(pluginManager.isEnabled('lastfm-scrobbler')).toBe(false);
    expect(pluginManager.isEnabled('sponsorblock')).toBe(true);
    expect(pluginManager.getStates()['lastfm-scrobbler']).toBe(true);

    playLogSwitch(song('a'));
    playLogSwitch(song('b'));
    expect(invokeMock.mock.calls.some((c) => c[0] === 'db_log_play')).toBe(false);

    setPrivate(false);
    expect(pluginManager.isEnabled('lastfm-scrobbler')).toBe(true);
    playLogSwitch(song('c'));
    expect(invokeMock.mock.calls.some((c) => c[0] === 'db_log_play')).toBe(true);
  });
});
