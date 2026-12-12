import { isInsideDialog, isTypingEvent } from '../utils/dom';

export type KeyboardAction =
  | 'toggle-play'
  | 'next'
  | 'prev'
  | 'seek-forward'
  | 'seek-back'
  | 'next-chapter'
  | 'prev-chapter'
  | 'volume-up'
  | 'volume-down'
  | 'mute'
  | 'nav-back'
  | 'nav-forward';

export interface KeyboardHandler {
  (action: KeyboardAction): void;
}

let handler: KeyboardHandler | null = null;

// jak w Spotify: same strzałki przewijają listy, utwory i głośność są pod Ctrl (Cmd), Alt to wstecz/dalej
const ARROW_KEYS: Record<string, KeyboardAction> = {
  'shift:ArrowLeft': 'seek-back',
  'shift:ArrowRight': 'seek-forward',
  'mod+shift:ArrowLeft': 'prev-chapter',
  'mod+shift:ArrowRight': 'next-chapter',
  'alt:ArrowLeft': 'nav-back',
  'alt:ArrowRight': 'nav-forward',
  'mod:ArrowLeft': 'prev',
  'mod:ArrowRight': 'next',
  'mod:ArrowUp': 'volume-up',
  'mod:ArrowDown': 'volume-down',
};

export function registerKeyboardHandler(h: KeyboardHandler) {
  handler = h;
}

export function setupKeyboardShortcuts(enabled: boolean) {
  const onKey = (e: KeyboardEvent) => {
    if (!enabled || !handler) return;
    if (isTypingEvent(e) || isInsideDialog(e)) return;
    if (e.defaultPrevented || (e.repeat && e.code === 'Space')) return;
    // Spacja na elemencie wybranym z klawiatury naciska go; po kliknięciu myszą dalej przełącza odtwarzanie
    const el = e.target as HTMLElement | null;
    if (
      e.code === 'Space' &&
      el?.matches?.(':focus-visible') &&
      el.closest('button, a, [role="button"], [role="slider"], [role="menuitem"], [role="option"]')
    )
      return;
    const letterCombo = (e.ctrlKey || e.metaKey || e.altKey) && e.code.startsWith('Key');
    if (letterCombo) return;

    const mods = [(e.ctrlKey || e.metaKey) && 'mod', e.altKey && 'alt', e.shiftKey && 'shift']
      .filter(Boolean)
      .join('+');
    const pick = ARROW_KEYS[`${mods}:${e.code}`];
    if (pick) {
      e.preventDefault();
      handler(pick);
    } else if (e.code.startsWith('Arrow')) {
      return;
    } else if (e.code === 'Space') {
      e.preventDefault();
      handler('toggle-play');
    } else if (e.code === 'KeyM') {
      handler('mute');
    } else if (e.code === 'KeyN' && !e.shiftKey) {
      handler('next');
    } else if (e.code === 'KeyP' && !e.shiftKey) {
      handler('prev');
    }
  };

  window.addEventListener('keydown', onKey);
  return () => window.removeEventListener('keydown', onKey);
}

import { ZenithPlugin } from './types';

export const keyboardShortcutsPlugin: ZenithPlugin = {
  id: 'keyboard-shortcuts',
  name: 'Keyboard shortcuts',
  description:
    'Space = play/pause, Ctrl+←/→ or P/N = prev/next, Shift+←/→ = seek ±10s, Ctrl+Shift+←/→ = chapters, Ctrl+↑/↓ = volume, M = mute, Alt+←/→ = back/forward, Ctrl+F or / = search.',
  defaultEnabled: true,
  always: true,
};
