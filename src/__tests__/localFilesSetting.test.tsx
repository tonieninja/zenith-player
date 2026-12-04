import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

let picked: () => Promise<unknown> = async () => null;
let onScan: ((e: { payload: unknown }) => void) | null = null;
let status = { count: 5, folders: [5], skipped: 0 };
const invoke = vi.fn(async (cmd: string, _args?: unknown): Promise<unknown> => {
  if (cmd === 'local_pick_folder') return picked();
  if (cmd === 'local_status') return status;
  return undefined;
});
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...a: unknown[]) => invoke(...(a as [string])),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (_name: string, cb: (e: { payload: unknown }) => void) => {
    onScan = cb;
    return () => {};
  }),
}));
const toast = vi.fn();
vi.mock('../components/Toast', () => ({ pushToast: (...a: unknown[]) => toast(...a) }));

const { LocalFilesSetting } = await import('../components/LocalFilesSetting');

const KEY = 'zenith_local_folders';
const folders = () => JSON.parse(localStorage.getItem(KEY) || '[]');
const scans = () => invoke.mock.calls.filter(([c]) => c === 'local_scan').length;

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});
afterEach(() => {
  localStorage.clear();
  invoke.mockClear();
  toast.mockClear();
  document.body.innerHTML = '';
});

async function mount() {
  const el = document.createElement('div');
  document.body.appendChild(el);
  await act(async () => createRoot(el).render(<LocalFilesSetting lang="en" />));
  return el;
}

const pick = (el: HTMLElement) =>
  act(async () => el.querySelector<HTMLButtonElement>('.local-files-pick')!.click());

describe('local folders setting', () => {
  it('adds the picked folder once and ignores a cancelled picker', async () => {
    const el = await mount();
    picked = async () => null;
    await pick(el);
    expect(folders()).toEqual([]);
    expect(scans()).toBe(0);

    picked = async () => 'D:\\Muzyka';
    await pick(el);
    await pick(el);
    expect(folders()).toEqual(['D:\\Muzyka']);
    expect(scans()).toBe(1);
    expect(el.querySelector('input')).toBeNull();
  });

  it('falls back to typing the path when the picker fails', async () => {
    const el = await mount();
    picked = async () => Promise.reject('no gtk');
    await pick(el);
    expect(toast).toHaveBeenCalledWith(expect.stringContaining('no gtk'), 'error');
    const input = el.querySelector<HTMLInputElement>('input')!;
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!;
    act(() => {
      setValue.call(input, ' ~/Muzyka ');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await act(async () => el.querySelector('form')!.requestSubmit());
    expect(folders()).toEqual(['~/Muzyka']);
  });

  it('shows files per folder and skipped files after a scan', async () => {
    localStorage.setItem(KEY, JSON.stringify(['D:/Muzyka']));
    const el = await mount();
    expect(el.querySelector('.local-files-n')?.textContent).toBe('5 files');
    expect(el.textContent).not.toContain('skipped');
    status = { count: 5, folders: [5], skipped: 4 };
    await act(async () => onScan!({ payload: { done: true, seen: 9, total: 9 } }));
    expect(el.textContent).toContain('4 files skipped');
    expect(invoke).toHaveBeenLastCalledWith('local_status', { folders: ['D:/Muzyka'] });
  });
});
