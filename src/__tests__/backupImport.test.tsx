import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeAll, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn(async (_cmd: string, _args?: unknown): Promise<unknown> => ({
  prefs: { zenith_queue_persist: 'from-backup' },
  skipped: 2,
}));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...a: unknown[]) => invoke(...(a as [string])),
}));
const toasts: string[] = [];
vi.mock('../components/Toast', () => ({ pushToast: (m: string) => toasts.push(m) }));

const { BackupSetting } = await import('../components/BackupSetting');
const { savePersistedQueue, savePersistedProgress } = await import('../plugins/queuePersist');

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});

describe('restoring a backup', () => {
  it('keeps the restored queue until the reload and says how many entries were skipped', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout'] });
    const el = document.createElement('div');
    document.body.append(el);
    await act(async () => createRoot(el).render(<BackupSetting lang="en" />));
    const input = el.querySelector<HTMLInputElement>('[data-testid="backup-file"]')!;
    const file = new File(['{}'], 'zenith-backup.json', { type: 'application/json' });
    Object.defineProperty(input, 'files', { value: [file] });
    await act(async () => {
      input.dispatchEvent(new Event('change', { bubbles: true }));
      await Promise.resolve();
    });
    await vi.waitFor(() => expect(toasts.length).toBe(1));
    expect(toasts[0]).toBe('Backup restored, entries skipped: 2. Zenith reloads');
    expect(localStorage.getItem('zenith_queue_persist')).toBe('from-backup');
    // to robi okno przy beforeunload, tuż przed przeładowaniem
    const track = { id: 'abcdefghijk', type: 'track' as const, title: 'T', artist: 'A', cover: '' };
    expect(savePersistedQueue([track], 0, null)).toBe(false);
    savePersistedProgress('abcdefghijk', 10, true);
    expect(localStorage.getItem('zenith_queue_persist')).toBe('from-backup');
    expect(localStorage.getItem('zenith_queue_pos')).toBeNull();
    vi.useRealTimers();
  });
});
