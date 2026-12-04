import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.hoisted(() => vi.fn(async (..._: unknown[]) => true));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

import { ytmHistoryPlugin } from '../plugins/ytmHistory';

const info = (id: string, duration = 200) => ({
  id,
  title: 'Paper Lanterns',
  artist: 'The Quiet Orbit',
  duration,
  position: 0,
  isPlaying: true,
});

describe('send listening history to YouTube Music', () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ['Date'] });
    invoke.mockClear();
    localStorage.clear();
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });
  const listen = (s: number) => vi.setSystemTime(Date.now() + s * 1000);
  const flush = () => new Promise((r) => setTimeout(r, 0));

  it('is off by default and lives in the settings, not the plugins panel', () => {
    expect(ytmHistoryPlugin.defaultEnabled).toBe(false);
    expect(ytmHistoryPlugin.core).toBe('toggle');
  });

  it('reports the play once after half the song was heard', async () => {
    ytmHistoryPlugin.onTrackChange?.(info('aaaaaaaaaa1'), null);
    listen(60);
    ytmHistoryPlugin.onPlayStateChange?.(true);
    expect(invoke).not.toHaveBeenCalled();
    listen(41);
    ytmHistoryPlugin.onPlayStateChange?.(false);
    ytmHistoryPlugin.onPlayStateChange?.(true);
    await flush();
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith('ytm_report_play', { id: 'aaaaaaaaaa1' });
  });

  it('never reports a song of 30 s or less', async () => {
    ytmHistoryPlugin.onTrackChange?.(info('aaaaaaaaaa2', 30), null);
    listen(30);
    ytmHistoryPlugin.onPlayStateChange?.(false);
    await flush();
    expect(invoke).not.toHaveBeenCalled();
  });

  it('sends nothing offline and does not queue it for later', async () => {
    vi.spyOn(navigator, 'onLine', 'get').mockReturnValue(false);
    ytmHistoryPlugin.onTrackChange?.(info('aaaaaaaaaa3'), null);
    listen(150);
    ytmHistoryPlugin.onPlayStateChange?.(false);
    await flush();
    expect(invoke).not.toHaveBeenCalled();
    vi.restoreAllMocks();
    ytmHistoryPlugin.onEnable?.();
    await flush();
    expect(invoke).not.toHaveBeenCalled();
    expect(localStorage.getItem('zenith.ytmhistory.queue')).toBeNull();
  });

  it('a failed report is dropped instead of queued', async () => {
    invoke.mockRejectedValueOnce(new Error('stats http 500'));
    ytmHistoryPlugin.onTrackChange?.(info('aaaaaaaaaa4'), null);
    listen(150);
    ytmHistoryPlugin.onPlayStateChange?.(false);
    await flush();
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(localStorage.getItem('zenith.ytmhistory.queue')).toBeNull();
  });
});
