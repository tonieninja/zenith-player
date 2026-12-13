import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import './languages';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async (cmd: string) =>
    ['user_plugins_list', 'content_regions', 'system_fonts'].includes(cmd)
      ? []
      : cmd === 'proxy_get'
        ? ''
        : null
  ),
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}), emit: vi.fn() }));
vi.mock('../audio/engine', async (orig) => ({
  ...(await orig<typeof import('../audio/engine')>()),
  isNativeAudio: () => true,
}));

const { SettingsPage } = await import('../components/settings/SettingsPage');
const { EffectsButton } = await import('../components/player/EffectsButton');
const { PLUGIN_OPTIONS } = await import('../components/settings/PluginOptions');
const registry = await import('../components/settings/registry');
const { ALL_PLUGINS, pluginManager } = await import('../plugins');
const { getCrossfadeSeconds, saveCrossfadeSeconds } = await import('../plugins/crossfade');
const { getEffects, setEffects, skipSilence } = await import('../plugins/playbackSpeed');
const { LANGUAGES, translations } = await import('../i18n');
type Props = Parameters<typeof SettingsPage>[0];
const { SETTINGS, SETTINGS_CATEGORIES, findSettings, settingText } = registry;
const t = translations.en;

let root: Root;
let el: HTMLElement;
beforeAll(() => {
  Element.prototype.scrollIntoView = () => {};
  Element.prototype.scrollTo = () => {};
});
beforeEach(() => {
  localStorage.clear();
  pluginManager.reloadFromStorage();
  el = document.createElement('div');
  document.body.appendChild(el);
  root = createRoot(el);
});
afterEach(async () => {
  await act(async () => root.unmount());
  document.body.innerHTML = '';
});

const noop = () => {};
const onRegion = vi.fn();
async function show(target: Props['target'], more: Partial<Props> = {}) {
  await act(async () =>
    root.render(
      <SettingsPage
        lang="en"
        target={target}
        onCategory={noop}
        pluginStates={pluginManager.getChoices()}
        togglePlugin={noop}
        currentTrack={null}
        onPlayTrack={noop}
        onDownloads={noop}
        account={null}
        onSignIn={noop}
        onSignOut={noop}
        onTaste={noop}
        onMoveMusic={noop}
        onImportSession={async () => false}
        onRememberLogin={async () => {}}
        discordClientId=""
        onDiscordClientId={noop}
        onLanguage={noop}
        onRegion={onRegion}
        hiddenShelves={{}}
        onShowShelf={noop}
        onReplayOnboarding={noop}
        update={{
          version: '1.0.0',
          status: null,
          busy: false,
          installing: false,
          onCheck: noop,
          onInstall: noop,
        }}
        {...more}
      />
    )
  );
}
const ids = () =>
  [...el.querySelectorAll('[data-setting]')].map((n) => n.getAttribute('data-setting'));
const row = (id: string) => el.querySelector(`[data-setting="${id}"]`)!;
const type = (value: string) =>
  act(async () => {
    const input = el.querySelector<HTMLInputElement>('[data-find]')!;
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, value);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });

describe('settings registry', () => {
  it('has every feature exactly once, with a name and a description in each language', () => {
    const all = SETTINGS.map((e) => e.id);
    expect(new Set(all).size).toBe(all.length);
    // pętla A-B nie ma czego ustawiać: steruje nią przycisk w okienku efektów
    for (const p of ALL_PLUGINS) if (p.id !== 'ab-loop') expect(all, p.id).toContain(p.id);
    for (const id of Object.keys(PLUGIN_OPTIONS)) expect(all).toContain(id);
    for (const { code } of LANGUAGES)
      for (const e of SETTINGS) {
        const { name, desc } = settingText(e, code);
        expect(name, `${code} ${e.id}`).toBeTruthy();
        if (!e.text) expect(desc, `${code} ${e.id}`).toBeTruthy();
        if (!e.text) expect(name === registry.pluginOf(e.id)?.id).toBe(false);
      }
    for (const cat of SETTINGS_CATEGORIES)
      expect(
        SETTINGS.some((e) => e.cat === cat),
        cat
      ).toBe(true);
  });

  it('finds a setting by its name in any language and by the text of its options', () => {
    expect(findSettings('crossfade').get('crossfade')).toBe('title');
    expect(findSettings('plynne przejscia').get('crossfade')).toBe('title');
    expect(findSettings('überblenden').get('crossfade')).toBe('title');
    expect(findSettings('api key').get('lastfm-scrobbler')).toBe('options');
    expect(findSettings('qwertyuiop').size).toBe(0);
    expect(findSettings('  ').size).toBe(0);
  });
});

describe('settings page', () => {
  it('renders every category without an error', async () => {
    for (const cat of SETTINGS_CATEGORIES) {
      await show({ cat });
      expect(ids().length, cat).toBeGreaterThan(0);
      expect(el.querySelector('[aria-current="page"]')?.getAttribute('data-testid')).toBe(
        `settings-cat-${cat}`
      );
    }
  });

  it('opens straight on the setting it was asked for', async () => {
    await show({ cat: 'playback', id: 'crossfade' });
    const open = [...el.querySelectorAll('.setting-expand[aria-expanded="true"]')];
    expect(open.map((b) => b.getAttribute('aria-label'))).toEqual(['Options: Crossfade']);
    expect(row('crossfade').classList.contains('is-target')).toBe(true);
  });

  it('search shows working rows from every category, opened when only an option matched', async () => {
    await show({ cat: 'account' });
    await type('webhook');
    expect(ids()).toEqual(['webhook']);
    expect(row('webhook').querySelector('[role="switch"]')).toBeTruthy();
    expect(row('webhook').querySelector('.setting-options')).toBeNull();

    await type('api key');
    expect(row('lastfm-scrobbler').querySelector('.setting-options')).toBeTruthy();

    await type('qwertyuiop');
    expect(el.querySelector('[role="status"]')?.textContent).toContain('qwertyuiop');
  });

  it('restores one category on the second click and leaves the others alone', async () => {
    saveCrossfadeSeconds(11);
    skipSilence.set(true);
    pluginManager.setEnabled('crossfade', true);
    pluginManager.setEnabled('sponsorblock', true);
    await show({ cat: 'playback' });
    const button = () => el.querySelector<HTMLButtonElement>('.settings-head button')!;
    await act(async () => button().click());
    expect(getCrossfadeSeconds()).toBe(11);
    expect(button().textContent).toBe(t.confirmClick);
    await act(async () => button().click());
    expect(getCrossfadeSeconds()).toBe(6);
    expect(skipSilence.get()).toBe(false);
    expect(pluginManager.isEnabled('crossfade')).toBe(false);
    expect(pluginManager.isEnabled('sponsorblock')).toBe(true);
    expect(onRegion).not.toHaveBeenCalled();
  });

  it('restoring defaults keeps accounts, folders and the blocked list', async () => {
    localStorage.setItem('zenith_blocked_artists', '["Somebody"]');
    localStorage.setItem('zenith_webhook_url', 'https://example.org/hook');
    for (const cat of SETTINGS_CATEGORIES.filter((c) => c !== 'about')) {
      await show({ cat });
      const b = el.querySelector<HTMLButtonElement>('.settings-head button')!;
      await act(async () => b.click());
      await act(async () => b.click());
    }
    expect(localStorage.getItem('zenith_blocked_artists')).toBe('["Somebody"]');
    expect(localStorage.getItem('zenith_webhook_url')).toBe('https://example.org/hook');
    expect(onRegion).toHaveBeenCalledTimes(1);
  });

  it('opens the options of a feature that needs setting up as soon as it is turned on', async () => {
    await show({ cat: 'advanced' });
    expect(row('webhook').querySelector('.setting-options')).toBeNull();
    await show({ cat: 'advanced' }, { pluginStates: { webhook: true } });
    expect(row('webhook').querySelector('.setting-options input')).toBeTruthy();
  });

  it('says why a feature is missing on this system instead of hiding it', async () => {
    const ua = vi
      .spyOn(navigator, 'userAgent', 'get')
      .mockReturnValue('Mozilla/5.0 (X11; Linux x86_64)');
    await show({ cat: 'shortcuts' });
    expect(row('taskbar-buttons').classList.contains('is-unavailable')).toBe(true);
    expect(row('taskbar-buttons').textContent).toContain('Works only on Windows.');
    expect(row('taskbar-buttons').querySelector('[role="switch"]')).toBeNull();
    ua.mockRestore();
  });
});

describe('effects in the player bar', () => {
  it('changes speed, key and reverb together with a preset and shows that something is on', async () => {
    setEffects({ speed: 1, pitch: 0, reverb: 0 });
    const onEqualizer = vi.fn();
    await act(async () =>
      root.render(<EffectsButton t={t} canLoop getTime={() => 0} onEqualizer={onEqualizer} />)
    );
    const button = el.querySelector<HTMLButtonElement>('button')!;
    expect(button.classList.contains('active')).toBe(false);
    await act(async () => button.click());
    const panel = document.querySelector('[role="dialog"]')!;
    const presets = [...panel.querySelectorAll<HTMLButtonElement>('.effects-preset')];
    await act(async () => presets.find((b) => b.textContent === t.presetSlowed)!.click());
    expect(getEffects()).toEqual({ speed: 0.85, pitch: -3, reverb: 0.35 });
    expect(button.classList.contains('active')).toBe(true);
    const speed = panel.querySelector<HTMLInputElement>(`input[aria-label="${t.playbackSpeed}"]`)!;
    expect(speed.getAttribute('aria-valuetext')).toBe('0.85×');

    await act(async () => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })));
    expect(document.querySelector('[role="dialog"]')).toBeNull();
    setEffects({ speed: 1, pitch: 0, reverb: 0 });

    await act(async () => button.click());
    await act(async () =>
      document.querySelector<HTMLElement>('[data-testid="effects-equalizer"]')!.click()
    );
    expect(onEqualizer).toHaveBeenCalledOnce();
    expect(document.querySelector('[role="dialog"]')).toBeNull();
  });
});
