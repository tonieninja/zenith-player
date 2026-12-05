import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

let status = { supported: true, installed: false, downloadMb: 58 };
const invoke = vi.fn(async (cmd: string): Promise<unknown> => {
  if (cmd === 'karaoke_status') return status;
  if (cmd === 'karaoke_install') {
    status = { ...status, installed: true };
    return undefined;
  }
  if (cmd === 'karaoke_remove') {
    status = { ...status, installed: false };
    return undefined;
  }
  return undefined;
});
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...a: unknown[]) => invoke(...(a as [string])),
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => undefined }));

const { KaraokeSettings } = await import('../components/plugins/KaraokeSettings');
const { ALL_PLUGINS, PLUGIN_ORDER } = await import('../plugins');
const { translations } = await import('../i18n');
const t = translations.en;

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});
afterEach(() => {
  invoke.mockClear();
  document.body.innerHTML = '';
});

async function render() {
  const el = document.createElement('div');
  document.body.appendChild(el);
  await act(async () => createRoot(el).render(<KaraokeSettings t={t} />));
  return el;
}

const button = (el: ParentNode, text: string) =>
  [...el.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent === text)!;

describe('karaoke plugin', () => {
  it('is registered next to the other playback tools', () => {
    expect(ALL_PLUGINS.some((p) => p.id === 'karaoke')).toBe(true);
    expect(PLUGIN_ORDER.indexOf('karaoke')).toBe(PLUGIN_ORDER.indexOf('ab-loop') + 1);
  });

  it('says so when this computer has no runtime build', async () => {
    status = { supported: false, installed: false, downloadMb: 0 };
    const el = await render();
    expect(el.textContent).toContain(t.karaokeUnsupported);
    expect(el.querySelector('button')).toBeNull();
  });

  it('downloads once with the size shown, then offers to delete the files', async () => {
    status = { supported: true, installed: false, downloadMb: 58 };
    const el = await render();
    expect(el.textContent).toContain(t.karaokeNeedsDownload);
    await act(async () => button(el, t.karaokeDownload.replace('{mb}', '58')).click());
    expect(invoke).toHaveBeenCalledWith('karaoke_install');
    expect(el.textContent).toContain(t.karaokeInstalled);
    await act(async () => button(el, t.karaokeRemove).click());
    expect(invoke).toHaveBeenCalledWith('karaoke_remove');
    expect(el.textContent).toContain(t.karaokeNeedsDownload);
    expect(el.textContent).toContain('Ultimate Vocal Remover');
  });
});
