import { useSyncExternalStore } from 'react';
import type { Strings } from '../i18n';
import { CAN_RECOGNIZE, isMac } from '../utils/auxWindow';
import { isInsideDialog, isTypingEvent } from '../utils/dom';
import { prettyAccelerator } from './globalHotkeys';
import { ZenithPlugin } from './types';

type ActionInfo = {
  label: keyof Strings;
  keys: string[];
  /** Przytrzymany klawisz powtarza akcję. */
  repeat?: true;
  /** Działa też podczas pisania, o ile skrót ma Ctrl albo jest klawiszem F. */
  typing?: true;
};

const action = (
  label: keyof Strings,
  keys: string[],
  extra: Omit<ActionInfo, 'label' | 'keys'> = {}
): ActionInfo => ({ label, keys, ...extra });

// jak w Spotify: same strzałki przewijają listy, utwory i głośność są pod Ctrl (Cmd), Alt to wstecz/dalej
const PLAYBACK = {
  'toggle-play': action('hkAction_toggle_play', ['Space']),
  next: action('hkAction_next', ['Ctrl+ArrowRight', 'N'], { repeat: true }),
  prev: action('hkAction_prev', ['Ctrl+ArrowLeft', 'P'], { repeat: true }),
  'seek-forward': action('hkAction_seek_forward', ['Shift+ArrowRight'], { repeat: true }),
  'seek-back': action('hkAction_seek_back', ['Shift+ArrowLeft'], { repeat: true }),
  'next-chapter': action('hkAction_next_chapter', ['Ctrl+Shift+ArrowRight'], { repeat: true }),
  'prev-chapter': action('hkAction_prev_chapter', ['Ctrl+Shift+ArrowLeft'], { repeat: true }),
  'volume-up': action('hkAction_volume_up', ['Ctrl+ArrowUp'], { repeat: true }),
  'volume-down': action('hkAction_volume_down', ['Ctrl+ArrowDown'], { repeat: true }),
  mute: action('mute', ['M']),
  like: action('hkAction_like', ['L']),
  dislike: action('hkAction_dislike', ['Shift+L']),
  'toggle-shuffle': action('shuffle', ['S']),
  'cycle-loop': action('loop', ['R']),
} satisfies Record<string, ActionInfo>;

const WINDOW = {
  palette: action('paletteTitle', ['Ctrl+K'], { typing: true }),
  search: action('hkAction_search', ['/'], { typing: true }),
  find: action('hkAction_find', ['Ctrl+F'], { typing: true }),
  recognize: action('hkAction_recognize', []),
  'nav-back': action('back', ['Alt+ArrowLeft'], { repeat: true }),
  'nav-forward': action('navForward', ['Alt+ArrowRight'], { repeat: true }),
  'now-playing': action('nowPlaying', ['I']),
  queue: action('openQueue', ['Q']),
  fullscreen: action('fullScreen', ['F11'], { typing: true }),
  'mini-player': action('pluginName_mini-player', []),
  settings: action('settings', ['Ctrl+,'], { typing: true }),
  'zoom-in': action('zoomIn', ['Ctrl+Plus', 'Ctrl+='], { typing: true, repeat: true }),
  'zoom-out': action('zoomOut', ['Ctrl+-'], { typing: true, repeat: true }),
  'zoom-reset': action('zoomReset', ['Ctrl+0'], { typing: true }),
  'nerd-stats': action('nerdStats', ['Shift+I']),
  shortcuts: action('pluginName_keyboard-shortcuts', ['?']),
} satisfies Record<string, ActionInfo>;

export type KeyAction = keyof typeof PLAYBACK | keyof typeof WINDOW;
export const KEY_ACTIONS: Record<KeyAction, ActionInfo> = { ...PLAYBACK, ...WINDOW };
export const PLAYBACK_ACTIONS = Object.keys(PLAYBACK) as KeyAction[];
export const WINDOW_ACTIONS = (Object.keys(WINDOW) as KeyAction[]).filter(
  (a) => a !== 'recognize' || CAN_RECOGNIZE
);
const ALL = Object.keys(KEY_ACTIONS) as KeyAction[];

export type KeyBindings = Record<KeyAction, string[]>;

const STORE = 'zenith_window_keys';
const listeners = new Set<() => void>();
let current: KeyBindings | null = null;

/** Zapisane są tylko zmienione akcje, więc nowe domyślne skróty dojdą po aktualizacji. */
export function getKeyBindings(): KeyBindings {
  if (current) return current;
  let saved: Partial<Record<string, unknown>> = {};
  try {
    saved = (JSON.parse(localStorage.getItem(STORE) || '{}') as typeof saved | null) ?? {};
  } catch {
    // uszkodzony zapis to domyślne skróty
  }
  const own = (a: KeyAction) => {
    const keys = saved[a];
    return Array.isArray(keys) ? keys.filter((k): k is string => typeof k === 'string') : null;
  };
  // skrót wybrany przez użytkownika wygrywa z domyślnym innej akcji, także dodanym w nowszej wersji
  const taken = new Set(ALL.flatMap((a) => own(a) ?? []));
  current = Object.fromEntries(
    ALL.map((a) => [a, own(a) ?? KEY_ACTIONS[a].keys.filter((k) => !taken.has(k))])
  ) as KeyBindings;
  return current;
}

function save(next: KeyBindings | null) {
  if (next) {
    const changed = ALL.filter((a) => next[a].join() !== KEY_ACTIONS[a].keys.join());
    localStorage.setItem(
      STORE,
      JSON.stringify(Object.fromEntries(changed.map((a) => [a, next[a]])))
    );
  } else localStorage.removeItem(STORE);
  current = next;
  listeners.forEach((cb) => cb());
}

export const resetKeyBindings = () => save(null);

export const removeKey = (from: KeyAction, combo: string) => {
  const all = getKeyBindings();
  save({ ...all, [from]: all[from].filter((k) => k !== combo) });
};

/** Skrót ma jedną akcję, więc poprzedniej go zabiera; zwraca ją, żeby było to widać. */
export function addKey(to: KeyAction, combo: string): KeyAction | null {
  const all = getKeyBindings();
  const from = ALL.find((a) => a !== to && all[a].includes(combo)) ?? null;
  save({
    ...all,
    ...(from && { [from]: all[from].filter((k) => k !== combo) }),
    [to]: [...all[to].filter((k) => k !== combo), combo],
  });
  return from;
}

export const useKeyBindings = () =>
  useSyncExternalStore((cb) => {
    listeners.add(cb);
    return () => listeners.delete(cb);
  }, getKeyBindings);

const MODIFIERS = [
  'Control',
  'Alt',
  'Shift',
  'Meta',
  'OS',
  'AltGraph',
  'Dead',
  'Process',
  'CapsLock',
];
type Pressed = Pick<KeyboardEvent, 'key' | 'code' | 'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey'>;

/** Skrót wciśniętego klawisza, np. „Ctrl+Shift+K”; znak bez wielkości liter, np. „?”, zawiera już Shift. */
export function comboOf(e: Pressed): string | null {
  if (MODIFIERS.includes(e.key)) return null;
  // Alt zmienia znak (AltGr, Option), a cyrylica nie ma liter łacińskich: wtedy liczy się miejsce klawisza
  const typed = e.altKey ? '' : e.key;
  const place = /^Key([A-Z])$/.exec(e.code)?.[1];
  const sign = typed.length === 1 && typed !== ' ';
  const symbol = sign && !place && typed.toLowerCase() === typed.toUpperCase();
  const name = /^[a-z]$/i.test(typed)
    ? typed.toUpperCase()
    : (place ??
      (typed === '+' ? 'Plus' : sign ? typed.toUpperCase() : e.code.replace(/^Digit/, '')));
  if (!name) return null;
  const mods = [
    (e.ctrlKey || e.metaKey) && 'Ctrl',
    e.altKey && 'Alt',
    e.shiftKey && !symbol && 'Shift',
  ];
  return [...mods, name].filter(Boolean).join('+');
}

// klawisze, którymi chodzi się po oknie i edytuje tekst
const RESERVED =
  /^((Shift\+)?(Escape|Tab|Enter|NumpadEnter)|Arrow\w+|Page\w+|Home|End|Ctrl\+[ACVXYZ]|Ctrl\+Shift\+[VZ]|Alt\+F4)$/;
export const isReserved = (combo: string) => RESERVED.test(combo);

// Ctrl+Alt to także AltGr, którym wpisuje się polskie litery
const WHILE_TYPING = /^(Ctrl\+(Shift\+)?[^+]|F\d+)$/;

export function prettyKey(combo: string): string {
  const text = prettyAccelerator(combo).replace(/Plus$/, '+');
  return isMac() ? text.replace('Ctrl', '⌘').replace('Alt', '⌥').replace('Shift', '⇧') : text;
}

/** „Wstecz” → „Wstecz (Alt + ←)”, a bez skrótu sama nazwa. */
export function withKey(text: string, a: KeyAction): string {
  const combo = getKeyBindings()[a][0];
  return combo ? `${text} (${prettyKey(combo)})` : text;
}

/** Akcja klawisza, który nie idzie już wtedy dalej, albo null, gdy należy do pola, przycisku lub okna dialogowego. */
export function keyAction(e: KeyboardEvent): KeyAction | null {
  if (e.defaultPrevented) return null;
  const combo = comboOf(e);
  if (!combo) return null;
  const bindings = getKeyBindings();
  const found = ALL.find((a) => bindings[a].includes(combo));
  if (!found) return null;
  const info = KEY_ACTIONS[found];
  if (isInsideDialog(e)) return null;
  if (isTypingEvent(e) && !(info.typing && WHILE_TYPING.test(combo))) return null;
  // Spacja na elemencie wybranym z klawiatury naciska go; po kliknięciu myszą dalej przełącza odtwarzanie
  const el = e.target as HTMLElement | null;
  const presses =
    e.code === 'Space' &&
    el?.matches?.(':focus-visible') &&
    el.closest('button, a, [role="button"], [role="slider"], [role="menuitem"], [role="option"]');
  if (presses) return null;
  e.preventDefault();
  return e.repeat && !info.repeat ? null : found;
}

export const keyboardShortcutsPlugin: ZenithPlugin = {
  id: 'keyboard-shortcuts',
  name: 'Keyboard shortcuts',
  description:
    'Playback, search, pages and the queue from the keyboard. Every shortcut can be changed or turned off, and ? shows the whole list.',
  defaultEnabled: true,
  always: true,
};
