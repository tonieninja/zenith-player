import { describe, expect, it, vi } from 'vitest';
import { ALL_PLUGINS, pluginManager, pluginSupported } from '../plugins';
import { taskbarButtonsPlugin } from '../plugins/taskbarButtons';
import { zenithLinksPlugin } from '../plugins/zenithLinks';
import { getEffects, setEffects } from '../plugins/playbackSpeed';

const CORE_ON = [
  'preload-next',
  'remember-session',
  'smart-lyrics',
  'media-session',
  'global-hotkeys',
  'keyboard-shortcuts',
  'system-tray',
];

describe('plugin defaults and grouping', () => {
  it('hides plugins that cannot work on this system', () => {
    const win = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Edg/131';
    const mac = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15';
    const linux = 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15';
    expect([win, mac, linux].map((ua) => pluginSupported(taskbarButtonsPlugin, ua))).toEqual([
      true,
      false,
      false,
    ]);
    expect([win, mac, linux].map((ua) => pluginSupported(zenithLinksPlugin, ua))).toEqual([
      true,
      false,
      true,
    ]);
    expect(pluginSupported(ALL_PLUGINS[0], mac)).toBe(true);
  });

  it('a fresh install starts with the core plugins and what other players turn on too', () => {
    const on = ALL_PLUGINS.filter((p) => p.defaultEnabled)
      .map((p) => p.id)
      .sort();
    expect(on).toEqual(
      [
        ...CORE_ON,
        'loudness-normalization',
        'taskbar-buttons',
        'window-title',
        'skip-disliked',
        'play-history',
        'ab-loop',
      ].sort()
    );
  });
});

describe('saved plugin choices after a storage restore', () => {
  it('reloadFromStorage picks up choices restored after import', () => {
    localStorage.setItem(
      'zenith_plugins_enabled',
      JSON.stringify({ crossfade: true, 'preload-next': false })
    );
    pluginManager.reloadFromStorage();
    expect(pluginManager.isEnabled('crossfade')).toBe(true);
    // wbudowanej funkcji nie wyłącza nawet stary zapis z czasów, gdy była wtyczką
    expect(pluginManager.isEnabled('preload-next')).toBe(true);
    expect(pluginManager.isEnabled('equalizer')).toBe(false);
    // nowe domyślne nie nadpisują zapisanego wyboru
    localStorage.setItem('zenith_plugins_enabled', JSON.stringify({ 'window-title': false }));
    pluginManager.reloadFromStorage();
    expect(pluginManager.isEnabled('window-title')).toBe(false);
    localStorage.removeItem('zenith_plugins_enabled');
    pluginManager.reloadFromStorage();
  });

  it('an effect left behind by a plugin that was off does not start playing after the update', () => {
    const load = (saved: Record<string, boolean>) => {
      setEffects({ speed: 1.25, pitch: 4, reverb: 0 });
      localStorage.setItem('zenith_karaoke_vocals_off', '1');
      localStorage.setItem('zenith_plugins_enabled', JSON.stringify(saved));
      pluginManager.reloadFromStorage();
    };
    load({ 'playback-speed': true, karaoke: true });
    expect(getEffects().speed).toBe(1.25);
    expect(localStorage.getItem('zenith_karaoke_vocals_off')).toBe('1');

    load({ 'playback-speed': false, karaoke: false });
    expect(getEffects()).toEqual({ speed: 1, pitch: 0, reverb: 0 });
    expect(localStorage.getItem('zenith_karaoke_vocals_off')).toBeNull();

    // przejście jest jednorazowe: efekt wybrany już po aktualizacji zostaje
    setEffects({ speed: 1.5 });
    pluginManager.reloadFromStorage();
    expect(getEffects().speed).toBe(1.5);
    localStorage.clear();
    setEffects({ speed: 1 });
  });

  it('leaves old settings alone until the copy from the database is back', async () => {
    const saved = JSON.stringify({ karaoke: false });
    localStorage.setItem('zenith_karaoke_vocals_off', '1');
    localStorage.setItem('zenith_plugins_enabled', saved);
    vi.resetModules();
    await import('../plugins');
    expect(localStorage.getItem('zenith_karaoke_vocals_off')).toBe('1');
    expect(localStorage.getItem('zenith_plugins_enabled')).toBe(saved);
    localStorage.clear();
  });
});
