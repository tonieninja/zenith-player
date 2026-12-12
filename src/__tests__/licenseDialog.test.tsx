import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { LicenseDialog } from '../components/LicenseDialog';
import { translations } from '../i18n';

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});

describe('LicenseDialog', () => {
  it('shows the notice, the third-party notices and the full AGPL text from inside the app', async () => {
    const onClose = vi.fn();
    const el = document.createElement('div');
    document.body.appendChild(el);
    await act(async () =>
      createRoot(el).render(<LicenseDialog t={translations.en} onClose={onClose} />)
    );
    await vi.waitFor(() => expect(document.querySelectorAll('.license-text')).toHaveLength(4));
    const text = document.querySelector('[data-testid="license-dialog"]')!.textContent!;
    expect(text).toContain('Zenith by tonieninja, https://github.com/tonieninja/zenith-player');
    expect(text).toContain('Third-party notices');
    expect(text).toContain('GNU AFFERO GENERAL PUBLIC LICENSE');
    expect(text).toContain('Libraries in Zenith');
    act(() => document.querySelector<HTMLButtonElement>('.np-cancel-btn')!.click());
    expect(onClose).toHaveBeenCalledOnce();
  });
});
