import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { ChannelInfo } from '../api/accounts';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
vi.mock('../api/youtube', () => ({ getRememberLogin: () => true }));

const { ChannelDialog } = await import('../components/ChannelDialog');
const { pickChannel } = await import('../api/accounts');
const { translations } = await import('../i18n');

const channel = (name: string, over: Partial<ChannelInfo> = {}): ChannelInfo => ({
  authUser: 0,
  pageId: '',
  syncId: name,
  name,
  handle: `@${name}`,
  email: 'ala@example.com',
  avatar: null,
  active: false,
  ...over,
});
const main = channel('Ala', { active: true });
const band = channel('Band', { pageId: '10203' });

let host: HTMLElement;
let root: Root;
const onPick = vi.fn();
const onClose = vi.fn();
const open = (known: ChannelInfo[]) =>
  act(async () =>
    root.render(<ChannelDialog known={known} lang="en" onPick={onPick} onClose={onClose} />)
  );
const dialog = () => document.querySelector('[data-testid="channel-dialog"]')!;
const rows = () => [...dialog().querySelectorAll<HTMLButtonElement>('.channel-row')];
const button = (text: string) =>
  [...dialog().querySelectorAll('button')].find((b) => b.textContent === text)!;

beforeEach(() => {
  vi.clearAllMocks();
  host = document.body.appendChild(document.createElement('div'));
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

it('picks another channel and remembers where to go back, the current one just closes', async () => {
  await open([main, band]);
  expect(invoke).not.toHaveBeenCalled();
  expect(rows().map((r) => r.getAttribute('aria-current'))).toEqual(['true', null]);
  act(() => rows()[0].click());
  expect(onClose).toHaveBeenCalledTimes(1);
  act(() => rows()[1].click());
  expect(onPick).toHaveBeenCalledWith(band, main);
});

it('loads the list itself and can try again after a failure', async () => {
  invoke.mockRejectedValueOnce('network').mockResolvedValueOnce([main]);
  await open([]);
  const status = () => dialog().querySelector('[role="status"]')!.textContent;
  expect(status()).toBe(translations.en.accountChannelsFailed);
  await act(async () => button(translations.en.retry).click());
  expect(rows()).toHaveLength(1);
  expect(status()).toBe(translations.en.accountChannelsOne);
});

it('sends only the ids Rust needs', async () => {
  await pickChannel(band);
  expect(invoke).toHaveBeenCalledWith('accounts_use_channel', {
    channel: { authUser: 0, pageId: '10203', syncId: 'Band' },
    persist: true,
  });
});
