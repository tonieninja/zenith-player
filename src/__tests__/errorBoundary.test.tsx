import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeAll, expect, it, vi } from 'vitest';
import { ErrorBoundary } from '../components/ErrorBoundary';
import { LANGUAGES } from '../i18n';

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});

function Boom(): never {
  throw new Error('boom');
}

it('shows the crash screen in every app language', async () => {
  vi.spyOn(console, 'error').mockImplementation(() => {});
  const titles = new Set<string>();
  for (const { code } of LANGUAGES) {
    localStorage.setItem('zenith_lang', code);
    const el = document.createElement('div');
    const root = createRoot(el);
    await act(async () =>
      root.render(
        <ErrorBoundary>
          <Boom />
        </ErrorBoundary>
      )
    );
    titles.add(el.querySelector('h1')!.textContent!);
    await act(async () => root.unmount());
  }
  expect(titles.size).toBe(LANGUAGES.length);
});
