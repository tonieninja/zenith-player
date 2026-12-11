import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeAll, expect, it, vi } from 'vitest';

const hit = (name: string, source: string) => ({ name, source, path: `${source}/${name}` });
vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (cmd: string) =>
    cmd === 'autoeq_search'
      ? [hit('HD 600', 'oratory1990'), hit('HD 600', 'crinacle'), hit('HD 650', 'oratory1990')]
      : null,
}));

const { HeadphoneProfile } = await import('../components/plugins/HeadphoneProfile');

beforeAll(() => {
  (globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});

it('lists each headphone model once with its measurements as choices', async () => {
  vi.useFakeTimers();
  const host = document.createElement('div');
  await act(async () => createRoot(host).render(<HeadphoneProfile lang="en" />));
  const input = host.querySelector<HTMLInputElement>('input[type="search"]')!;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, 'hd 6');
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  expect(host.textContent).toContain('Searching…');
  await act(async () => vi.advanceTimersByTimeAsync(450));
  const rows = [...host.querySelectorAll('.peq-hit')].map((r) => [
    r.querySelector('.peq-hit-name')!.textContent,
    [...r.querySelectorAll('button')].map((b) => b.textContent),
  ]);
  expect(rows).toEqual([
    ['HD 600', ['oratory1990', 'crinacle']],
    ['HD 650', ['oratory1990']],
  ]);
  expect(host.textContent).not.toContain('Searching…');
  vi.useRealTimers();
});
