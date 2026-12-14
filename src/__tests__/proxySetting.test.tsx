import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, expect, it, vi } from 'vitest';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

import { ProxySetting } from '../components/ProxySetting';
import { translations } from '../i18n';

const t = translations.en;
let root: Root | undefined;
let host: HTMLElement;

async function show(set: () => Promise<unknown>) {
  invoke.mockImplementation((cmd: string) =>
    cmd === 'proxy_get' ? Promise.resolve('socks5://me:•••@host:1080') : set()
  );
  host = document.body.appendChild(document.createElement('div'));
  root = createRoot(host);
  await act(async () => root?.render(<ProxySetting lang="en" />));
}

async function type(value: string) {
  const input = host.querySelector('input')!;
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!;
  await act(async () => {
    setter.call(input, value);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await act(async () => host.querySelector<HTMLButtonElement>('[type="submit"]')!.click());
}

const status = () => host.querySelector('[role="status"]')!.textContent;

afterEach(() => {
  act(() => root?.unmount());
  host.remove();
  invoke.mockReset();
});

it('says why a proxy was not saved and keeps what was typed', async () => {
  await show(() => Promise.reject('login'));
  await type('http://me:bad@host');
  expect(status()).toBe(t.proxyBadLogin);
  expect(host.querySelector('input')!.value).toBe('http://me:bad@host');
});

it('asks for a restart only when the running windows have no proxy yet', async () => {
  await show(() => Promise.resolve({ address: 'http://host', restart: true }));
  await type('http://host');
  expect(status()).toBe(t.proxyRestart);
  expect(host.textContent).toContain(t.updateRestart);
  invoke.mockImplementation(() => Promise.resolve({ address: '', restart: false }));
  await type('');
  expect(status()).toBe(t.proxyOff);
  expect(host.textContent).not.toContain(t.updateRestart);
});
