import { describe, expect, it } from 'vitest';
import { ALL_PLUGINS, PLUGIN_ORDER, pluginManager, pluginSupported } from '../plugins';
import { taskbarButtonsPlugin } from '../plugins/taskbarButtons';
import { zenithLinksPlugin } from '../plugins/zenithLinks';
import { PLUGIN_CATEGORY_ORDER } from '../plugins/types';
import { translations } from '../i18n';
import { pluginText } from '../i18n/plugins';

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
        'sleep-timer',
        'skip-disliked',
      ].sort()
    );
  });

  it('every plugin has a known category, a place in the order and texts in both languages', () => {
    for (const p of ALL_PLUGINS) {
      expect(PLUGIN_CATEGORY_ORDER).toContain(p.category);
      expect(PLUGIN_ORDER).toContain(p.id);
      for (const lang of ['en', 'pl'] as const) {
        const t = pluginText(lang, p.id, { name: '', desc: '' });
        expect(t.name, `${p.id} ${lang}`).not.toBe('');
        expect(t.desc).not.toMatch(/\u2014/);
      }
    }
    for (const c of PLUGIN_CATEGORY_ORDER) expect(translations.pl[`pluginCat_${c}`]).toBeTruthy();
  });

  it('groups come back in display order', () => {
    const g = pluginManager.byCategory();
    expect(Object.keys(g)).toEqual(PLUGIN_CATEGORY_ORDER);
    expect(g.sound[0].id).toBe('equalizer');
    expect(g.playback[0].id).toBe('preload-next');
    expect(ALL_PLUGINS.length).toBe(PLUGIN_ORDER.length);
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

  it('offline downloads is off for new users and kept for users who already download', () => {
    localStorage.removeItem('zenith_plugins_enabled');
    pluginManager.reloadFromStorage();
    expect(pluginManager.isEnabled('offline-downloads')).toBe(false);
    localStorage.setItem('zenith_plugins_enabled', JSON.stringify({ 'offline-downloads': true }));
    pluginManager.reloadFromStorage();
    expect(pluginManager.isEnabled('offline-downloads')).toBe(true);
    localStorage.removeItem('zenith_plugins_enabled');
    pluginManager.reloadFromStorage();
  });
});
