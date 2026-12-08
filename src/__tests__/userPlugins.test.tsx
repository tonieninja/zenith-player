import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

const { UserPlugins } = await import('../components/UserPlugins');
const { translations } = await import('../i18n');

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});
afterEach(() => {
  invoke.mockReset();
  document.body.innerHTML = '';
});

const PLUGIN = {
  id: 'skip-intros',
  name: 'Skip intros',
  version: '1.0.0',
  author: 'me',
  description: '',
  permissions: ['player'],
  main: 'main.js',
  enabled: false,
  error: null,
};

describe('user plugins', () => {
  it('lists permissions in plain words and turns a plugin on', async () => {
    invoke.mockResolvedValueOnce([PLUGIN]);
    const el = document.createElement('div');
    document.body.appendChild(el);
    await act(async () => createRoot(el).render(<UserPlugins t={translations.en} />));
    expect(el.textContent).toContain('Can: control playback');

    invoke.mockResolvedValueOnce([{ ...PLUGIN, enabled: true }]);
    await act(async () => el.querySelector<HTMLButtonElement>('[role="switch"]')!.click());
    expect(invoke).toHaveBeenLastCalledWith('user_plugins_set_enabled', {
      id: 'skip-intros',
      on: true,
    });
    expect(el.querySelector('[role="switch"]')?.getAttribute('aria-checked')).toBe('true');
  });

  it('removes a plugin with its data only on a second click', async () => {
    invoke.mockResolvedValueOnce([PLUGIN]);
    const el = document.createElement('div');
    document.body.appendChild(el);
    await act(async () => createRoot(el).render(<UserPlugins t={translations.en} />));
    const remove = () => el.querySelector<HTMLButtonElement>('[aria-label^="Remove"], .is-armed')!;
    await act(async () => remove().click());
    expect(invoke).not.toHaveBeenCalledWith('user_plugins_remove', expect.anything());
    expect(remove().textContent).toBe('Remove with data?');

    invoke.mockResolvedValueOnce([]);
    await act(async () => remove().click());
    expect(invoke).toHaveBeenLastCalledWith('user_plugins_remove', { id: 'skip-intros' });
  });

  it('shows why an install failed', async () => {
    invoke.mockResolvedValueOnce([]);
    const el = document.createElement('div');
    document.body.appendChild(el);
    await act(async () => createRoot(el).render(<UserPlugins t={translations.en} />));
    invoke.mockResolvedValueOnce('C:/x').mockRejectedValueOnce('manifest.json not found');
    await act(async () => el.querySelector<HTMLButtonElement>('.queue-clear-btn')!.click());
    expect(el.querySelector('[role="alert"]')?.textContent).toBe(
      'Plugin error: manifest.json not found'
    );
  });
});
