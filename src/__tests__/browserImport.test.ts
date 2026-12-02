import { describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

const { importErrorText } = await import('../components/BrowserImport');
const { translations } = await import('../i18n');

describe('browser import errors', () => {
  it('names the browser and tells what to do for each failure', () => {
    const t = translations.en;
    expect(importErrorText(t, 'locked', 'Edge')).toBe(t.biLocked.replace('{browser}', 'Edge'));
    expect(importErrorText(t, 'app_bound', 'Chrome')).toContain('Chrome');
    expect(importErrorText(t, 'no_google', 'Firefox')).toBe(
      t.biNoGoogle.replace('{browser}', 'Firefox')
    );
    expect(importErrorText(t, 'unreadable: disk', 'Brave')).toBe(
      t.biFailed.replace('{browser}', 'Brave')
    );
  });
});
