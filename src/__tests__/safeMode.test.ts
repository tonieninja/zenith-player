import { expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => undefined) }));

const { pluginManager } = await import('../plugins');
const { setPrivate } = await import('../plugins/privateSession');

const saved = () => JSON.parse(localStorage.getItem('zenith_plugins_enabled') || '{}');
const plugin = (id: string) => pluginManager.plugins.find((p) => p.id === id)!;

it('switches a silenced plugin off during a private session', () => {
  pluginManager.setEnabled('webhook', true);
  setPrivate(true, true);
  pluginManager.toggle('webhook');
  expect(saved().webhook).toBe(false);
  setPrivate(false, true);
});

it('runs nothing in safe mode but lets the user change what starts next time', async () => {
  pluginManager.setEnabled('sponsorblock', true);
  pluginManager.setEnabled('mini-player', true);
  const exists = vi.fn(async () => false);
  const hooks = ['global-hotkeys', 'mini-player'].map((id) => ({
    on: vi.spyOn(plugin(id), 'onEnable').mockResolvedValue(undefined as never),
    off: vi.spyOn(plugin(id), 'onDisable').mockResolvedValue(undefined as never),
  }));

  pluginManager.startSafe();
  const always = pluginManager.plugins.filter((p) => p.core === 'always').map((p) => p.id);
  const on = Object.entries(pluginManager.getStates()).filter(([, v]) => v);
  expect(on.map(([id]) => id).sort()).toEqual(always.sort());
  expect(pluginManager.isEnabled('sponsorblock')).toBe(false);
  expect(pluginManager.getChoices().sponsorblock).toBe(true);

  await pluginManager.restoreWindows(false, [], exists);
  await pluginManager.reconcileWindows(exists);
  expect(saved()['mini-player']).toBe(true);

  pluginManager.toggle('global-hotkeys');
  pluginManager.toggle('mini-player');
  pluginManager.toggle('sponsorblock');
  expect(saved()).toMatchObject({ 'mini-player': false, sponsorblock: false });
  for (const h of hooks) {
    expect(h.on).not.toHaveBeenCalled();
    expect(h.off).not.toHaveBeenCalled();
  }
});
