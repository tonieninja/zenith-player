import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';

const files = (installed: string[]) => ({
  supported: true,
  gpu: true,
  models: [
    { id: 'light', installed: installed.includes('light'), downloadMb: 74 },
    { id: 'balanced', installed: installed.includes('balanced'), downloadMb: 88 },
    { id: 'best', installed: installed.includes('best'), downloadMb: 486 },
  ],
});
let status: object = files([]);
const invoke = vi.fn(async (cmd: string, args?: { model: string }): Promise<unknown> => {
  if (cmd === 'karaoke_install') status = files([args!.model]);
  if (cmd === 'karaoke_remove') status = files([]);
  return cmd === 'karaoke_status' ? status : undefined;
});
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...a: unknown[]) => invoke(...(a as [string])),
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => undefined }));

const { KaraokeSettings } = await import('../components/plugins/KaraokeSettings');
const { getKaraokeModel } = await import('../plugins/karaoke');
const { translations } = await import('../i18n');
const t = translations.en;

afterEach(() => {
  invoke.mockClear();
  document.body.innerHTML = '';
  localStorage.clear();
});

async function render() {
  const el = document.createElement('div');
  document.body.appendChild(el);
  await act(async () => createRoot(el).render(<KaraokeSettings t={t} />));
  return el;
}

const button = (el: ParentNode, text: string) =>
  [...el.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent === text)!;

describe('karaoke files', () => {
  it('says so when this computer has no runtime build', async () => {
    status = { supported: false, gpu: false, models: [] };
    const el = await render();
    expect(el.textContent).toContain(t.settingNotHere);
    expect(el.querySelector('button')).toBeNull();
  });

  it('downloads once with the size shown, then offers to delete the files', async () => {
    status = files([]);
    const el = await render();
    expect(el.textContent).toContain(t.karaokeNeedsDownload);
    await act(async () => button(el, t.karaokeDownload.replace('{mb}', '74')).click());
    expect(invoke).toHaveBeenCalledWith('karaoke_install', { model: 'light' });
    expect(el.textContent).not.toContain(t.karaokeNeedsDownload);
    await act(async () => button(el, t.karaokeRemove).click());
    expect(invoke).toHaveBeenCalledWith('karaoke_remove');
    expect(el.textContent).toContain(t.karaokeNeedsDownload);
    expect(el.textContent).toContain('Ultimate Vocal Remover');
  });

  it('keeps the old model until the picked one is downloaded', async () => {
    status = files(['light', 'balanced']);
    const el = await render();
    const pick = async (name: string) => {
      await act(async () => el.querySelector<HTMLButtonElement>('.zen-select-trigger')!.click());
      const row = [...document.querySelectorAll<HTMLElement>('[role="option"]')].find(
        (o) => o.textContent === name
      )!;
      await act(async () => row.click());
    };
    await pick(t.karaokeBalanced);
    expect(getKaraokeModel()).toBe('balanced');
    await pick(t.karaokeBest);
    expect(getKaraokeModel()).toBe('balanced');
    await act(async () => button(el, t.karaokeDownload.replace('{mb}', '486')).click());
    expect(getKaraokeModel()).toBe('best');
  });
});
