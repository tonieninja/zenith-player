import { act, type ComponentProps } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const backend = vi.hoisted(() => ({
  suggestions: { texts: [], items: [] as { id: string }[] },
}));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async (cmd: string) => (cmd === 'ytm_suggestions' ? backend.suggestions : null)),
  convertFileSrc: (path: string) => path,
}));
vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(async () => {}),
  emitTo: vi.fn(async () => {}),
  listen: vi.fn(async () => () => {}),
}));
vi.mock('@tauri-apps/plugin-http', () => ({ fetch: vi.fn() }));

import { CommandPalette } from '../components/CommandPalette';
import { translations } from '../i18n';
import { resetKeyBindings } from '../plugins/keyboardShortcuts';
import './languages';

type Props = ComponentProps<typeof CommandPalette>;
const t = translations.en;
let root: Root;
const calls = {
  openSettings: vi.fn(),
  openLibrary: vi.fn(),
  runAction: vi.fn(),
  openPin: vi.fn(),
  onSearch: vi.fn(),
  onPick: vi.fn(),
  onClose: vi.fn(),
};

const input = () => document.querySelector<HTMLInputElement>('.command-palette input')!;
const rows = () => [...document.querySelectorAll<HTMLElement>('[role=option]')];
const title = (el: Element) => el.querySelector('.search-suggest-title')!.textContent;
const titles = () => rows().map(title);
const chosen = () => title(document.querySelector('[aria-selected=true]')!);
const key = (k: string, init: KeyboardEventInit = {}) =>
  act(async () => {
    input().dispatchEvent(
      new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init })
    );
  });
const type = (text: string) =>
  act(async () => {
    const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!;
    set.call(input(), text);
    input().dispatchEvent(new Event('input', { bubbles: true }));
  });

beforeEach(async () => {
  resetKeyBindings();
  Element.prototype.scrollIntoView = vi.fn();
  Object.values(calls).forEach((f) => f.mockReset());
  root = createRoot(document.body.appendChild(document.createElement('div')));
  const playlist = { id: 'VLPLaaaaaaaaaa', type: 'playlist', title: 'Road trip', artist: '' };
  const props = {
    lang: 'en',
    t,
    nav: { openSettings: calls.openSettings, openLibrary: calls.openLibrary, navigateTo: vi.fn() },
    home: { loadHome: vi.fn() },
    browse: { loadExplore: vi.fn(), openForYou: vi.fn() },
    feeds: { hiddenShelves: {} },
    library: { libAuthed: true, userPlaylists: [playlist] },
    hasTaste: false,
    ...calls,
  };
  await act(async () => root.render(<CommandPalette {...(props as unknown as Props)} />));
});
afterEach(async () => {
  await act(async () => root.unmount());
  document.body.replaceChildren();
});

it('opens on pages and actions with their shortcuts', () => {
  expect(document.activeElement).toBe(input());
  expect(titles()).toContain(t.home);
  const like = rows().find((r) => title(r) === t.hkAction_like)!;
  expect(like.querySelector('kbd')!.textContent).toBe('L');
});

it('finds actions, lists, settings and music with one query', async () => {
  await type('shuf');
  expect(chosen()).toBe(t.shuffle);
  await key('Enter');
  expect(calls.runAction).toHaveBeenCalledWith('toggle-shuffle');
  expect(calls.onClose).toHaveBeenCalled();

  await type('road');
  await key('Enter');
  expect(calls.openPin.mock.calls[0][0].title).toBe('Road trip');

  await type('crossfade');
  const setting = rows().find((r) => title(r) === t.pluginName_crossfade)!;
  await act(async () => setting.click());
  expect(calls.openSettings).toHaveBeenCalledWith('playback', 'crossfade');
});

it('a setting can be found by its name in another language', async () => {
  await type('przenikanie');
  expect(titles()).toContain(t.pluginName_crossfade);
});

it('anything unknown, also in another script, is a music search', async () => {
  for (const q of ['qqqxyz', 'Кино']) {
    await type(q);
    expect(chosen()).toBe(t.paletteMusic.replace('{q}', q));
    await key('Enter');
    expect(calls.onSearch).toHaveBeenLastCalledWith(q);
  }
});

it('suggestions come last, so they do not move the chosen row', async () => {
  vi.useFakeTimers();
  backend.suggestions.items = [
    { id: 'aaaaaaaaaaa', type: 'track', title: 'Queue song', artist: 'Someone' } as { id: string },
  ];
  await type('queue');
  const before = chosen();
  await act(() => vi.advanceTimersByTimeAsync(200));
  vi.useRealTimers();
  expect(titles().at(-1)).toBe('Queue song');
  expect(chosen()).toBe(before);
  await key('ArrowUp');
  await key('Enter');
  expect(calls.onPick.mock.calls[0][0].id).toBe('aaaaaaaaaaa');
});

it('its own shortcut closes it', async () => {
  await key('k', { code: 'KeyK', ctrlKey: true });
  expect(calls.onClose).toHaveBeenCalled();
});
