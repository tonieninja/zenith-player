import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { WindowKeysSettings } from '../components/plugins/WindowKeysSettings';
import { translations } from '../i18n';
import {
  addKey,
  comboOf,
  getKeyBindings,
  isReserved,
  KEY_ACTIONS,
  keyAction,
  prettyKey,
  removeKey,
  resetKeyBindings,
  withKey,
} from '../plugins/keyboardShortcuts';

const toasts = vi.hoisted(() => vi.fn());
vi.mock('../components/Toast', () => ({ pushToast: toasts }));

const t = translations.en;
const key = (code: string, k = '', init: KeyboardEventInit = {}) =>
  new KeyboardEvent('keydown', { code, key: k, bubbles: true, cancelable: true, ...init });

/** Akcja klawisza wciśniętego na stronie albo w danym elemencie. */
function press(e: KeyboardEvent, on: EventTarget = document.body) {
  let got: string | null = null;
  const listen = (x: Event) => void (got = keyAction(x as KeyboardEvent));
  window.addEventListener('keydown', listen);
  on.dispatchEvent(e);
  window.removeEventListener('keydown', listen);
  return got;
}

beforeEach(() => {
  localStorage.clear();
  resetKeyBindings();
});
afterEach(() => document.body.replaceChildren());

describe('names of pressed keys', () => {
  it('follow the letter of the layout, and the place of the key where there is no Latin letter', () => {
    expect(comboOf(key('KeyK', 'k', { ctrlKey: true }))).toBe('Ctrl+K');
    expect(comboOf(key('Semicolon', 'm'))).toBe('M');
    expect(comboOf(key('KeyK', 'л', { ctrlKey: true }))).toBe('Ctrl+K');
    expect(comboOf(key('KeyS', 'ś', { ctrlKey: true, altKey: true }))).toBe('Ctrl+Alt+S');
  });

  it('take a sign as typed, so / and ? work on every layout', () => {
    expect(comboOf(key('Slash', '/'))).toBe('/');
    expect(comboOf(key('Digit7', '/', { shiftKey: true }))).toBe('/');
    expect(comboOf(key('Minus', '?', { shiftKey: true }))).toBe('?');
    expect(comboOf(key('Comma', ',', { ctrlKey: true }))).toBe('Ctrl+,');
    expect(prettyKey(comboOf(key('Equal', '+', { ctrlKey: true, shiftKey: true }))!)).toBe(
      'Ctrl + +'
    );
  });

  it('wait for a real key and refuse keys that move around or edit text', () => {
    expect(comboOf(key('ControlLeft', 'Control', { ctrlKey: true }))).toBeNull();
    for (const k of ['Escape', 'Tab', 'Enter', 'ArrowDown', 'Ctrl+C', 'Ctrl+A', 'Alt+F4'])
      expect(isReserved(k), k).toBe(true);
    for (const k of ['L', 'Shift+ArrowLeft', 'Ctrl+K', 'F8']) expect(isReserved(k), k).toBe(false);
  });
});

describe('default shortcuts', () => {
  it('belong to one action each and are allowed', () => {
    const all = Object.values(KEY_ACTIONS).flatMap((a) => a.keys);
    expect(new Set(all).size).toBe(all.length);
    expect(all.filter(isReserved)).toEqual([]);
  });

  it('plain arrows scroll lists; tracks and volume need Ctrl, Alt goes back and forward', () => {
    const arrow = (code: string, init?: KeyboardEventInit) => press(key(code, code, init));
    expect(['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'].map((c) => arrow(c))).toEqual([
      null,
      null,
      null,
      null,
    ]);
    expect(arrow('ArrowRight', { ctrlKey: true })).toBe('next');
    expect(arrow('ArrowLeft', { metaKey: true })).toBe('prev');
    expect(arrow('ArrowUp', { ctrlKey: true })).toBe('volume-up');
    expect(arrow('ArrowLeft', { altKey: true })).toBe('nav-back');
    expect(arrow('ArrowRight', { shiftKey: true })).toBe('seek-forward');
    expect(arrow('ArrowRight', { ctrlKey: true, shiftKey: true })).toBe('next-chapter');
    expect(arrow('ArrowRight', { ctrlKey: true, altKey: true })).toBeNull();
  });

  it('like and dislike have their own keys, and Ctrl+V does nothing', () => {
    expect(press(key('KeyL', 'l'))).toBe('like');
    expect(press(key('KeyL', 'L', { shiftKey: true }))).toBe('dislike');
    expect(press(key('KeyV', 'v', { ctrlKey: true }))).toBeNull();
  });

  it('a held key repeats the volume, but not play/pause, which still must not scroll the page', () => {
    expect(press(key('ArrowUp', 'ArrowUp', { ctrlKey: true, repeat: true }))).toBe('volume-up');
    const held = key('Space', ' ', { repeat: true });
    expect(press(held)).toBeNull();
    expect(held.defaultPrevented).toBe(true);
  });

  it('while typing only Ctrl and F keys of the window work, and AltGr letters are text', () => {
    const input = document.body.appendChild(document.createElement('input'));
    input.focus();
    expect(press(key('KeyK', 'k', { ctrlKey: true }), input)).toBe('palette');
    expect(press(key('F11', 'F11'), input)).toBe('fullscreen');
    expect(press(key('Slash', '/'), input)).toBeNull();
    expect(press(key('ArrowLeft', 'ArrowLeft', { ctrlKey: true }), input)).toBeNull();
    addKey('find', 'Ctrl+Alt+S');
    expect(press(key('KeyS', 'ś', { ctrlKey: true, altKey: true }), input)).toBeNull();
  });
});

describe('changed shortcuts', () => {
  it('a taken shortcut moves to the new action, and only changes are stored', () => {
    expect(addKey('queue', 'M')).toBe('mute');
    expect(getKeyBindings().mute).toEqual([]);
    expect(getKeyBindings().queue).toEqual(['Q', 'M']);
    expect(press(key('KeyM', 'm'))).toBe('queue');
    expect(JSON.parse(localStorage.getItem('zenith_window_keys')!)).toEqual({
      mute: [],
      queue: ['Q', 'M'],
    });
  });

  it('survive a restart, also next to a damaged entry', async () => {
    localStorage.setItem('zenith_window_keys', '{"queue":["L"],"mute":5}');
    vi.resetModules();
    const fresh = await import('../plugins/keyboardShortcuts');
    const now = fresh.getKeyBindings();
    expect(now.queue).toEqual(['L']);
    expect(now.like).toEqual([]);
    expect(now.mute).toEqual(['M']);
  });

  it('a tooltip shows the current shortcut or none', () => {
    expect(withKey('Back', 'nav-back')).toBe('Back (Alt + ←)');
    removeKey('nav-back', 'Alt+ArrowLeft');
    expect(withKey('Back', 'nav-back')).toBe('Back');
  });
});

describe('shortcut editor', () => {
  let root: Root;
  const row = (a: string) => document.querySelector(`[data-testid="key-${a}"]`)!;
  const add = (a: string) => row(a).querySelector<HTMLButtonElement>('.key-add')!;
  const hit = (a: string, e: KeyboardEvent) => act(async () => void add(a).dispatchEvent(e));

  beforeEach(async () => {
    root = createRoot(document.body.appendChild(document.createElement('div')));
    await act(async () => root.render(<WindowKeysSettings t={t} />));
  });
  afterEach(() => act(async () => root.unmount()));

  it('records a shortcut, says whom it took it from, removes and restores', async () => {
    await act(async () => add('dislike').click());
    await hit('dislike', key('Enter', 'Enter'));
    expect(add('dislike').textContent).toBe(t.hkPress);
    await hit('dislike', key('KeyS', 's'));
    expect(row('dislike').textContent).toContain('S');
    expect(row('toggle-shuffle').querySelector('.key-chip')).toBeNull();
    expect(toasts.mock.calls[0][0]).toContain(t.shuffle);

    await act(async () => row('dislike').querySelector<HTMLButtonElement>('.key-chip')!.click());
    expect(getKeyBindings().dislike).toEqual(['S']);
    const reset = [...document.querySelectorAll('button')].find((b) => b.textContent === t.hkReset);
    await act(async () => reset!.click());
    expect(getKeyBindings()['toggle-shuffle']).toEqual(['S']);
  });

  it('Escape stops recording and changes nothing', async () => {
    await act(async () => add('mini-player').click());
    await hit('mini-player', key('Escape', 'Escape'));
    expect(add('mini-player').textContent).toBe('');
    expect(getKeyBindings()['mini-player']).toEqual([]);
  });
});
