import { type RefObject, useCallback, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { escapeTopModal, modalOpen } from '../components/ui/ModalOverlay';
import { useLatest } from '../hooks/useLatest';
import { clearSelection, selectAllRows } from '../hooks/useSelection';
import { type KeyAction, keyAction } from '../plugins/keyboardShortcuts';
import { isTypingEvent } from '../utils/dom';
import { setZoom, stepZoom } from '../utils/zoom';
import type { Dialogs } from './useDialogs';
import type { HistoryNav } from './useHistoryNav';
import type { Navigation } from './useNavigation';
import type { PlayerState } from './usePlayerState';
import type { PluginStatesBag } from './usePluginStates';

interface ShortcutsDeps {
  pageHistory: HistoryNav;
  searchInputRef: RefObject<HTMLInputElement | null>;
  dialogs: Dialogs;
  nav: Navigation;
  cinema: { on: boolean; idle: boolean; setCinema: (next: boolean) => void };
  toggleCinema: () => void;
  player: PlayerState;
  plugins: PluginStatesBag;
  /** Akcje odtwarzania, wspólne z zasobnikiem, skrótami globalnymi i mini odtwarzaczem. */
  hotkeyActionRef: RefObject<((action: string) => void) | null>;
}

export function useShortcuts({
  pageHistory,
  searchInputRef,
  dialogs,
  nav,
  cinema,
  toggleCinema,
  player,
  plugins,
  hotkeyActionRef,
}: ShortcutsDeps) {
  const { leavePlayer } = pageHistory;
  const { openSettings, activeTab, openPlayer } = nav;
  const {
    queueOpen,
    ctxMenu,
    setCtxMenu,
    setQueueOpen,
    setNerdOpen,
    paletteOpen,
    setPaletteOpen,
    setKeysOpen,
  } = dialogs;
  const openSettingsRef = useLatest(openSettings);
  // Escape cofa o jeden krok: z pełnego ekranu do odtwarzacza, z odtwarzacza na poprzednią stronę
  const escapePlayerRef = useLatest((): boolean => {
    if (cinema.on) cinema.setCinema(false);
    else if (activeTab === 'player') leavePlayer();
    else return false;
    return true;
  });
  const overlayStackRef = useLatest({
    queue: queueOpen,
    ctx: ctxMenu !== null,
  });
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = isTypingEvent(e);
      if (e.key === 'Escape') {
        if (
          document.querySelector(
            '.zen-select.open, .zen-popover.open, .hotkey-capture.listening, .track-drag-ghost'
          )
        )
          return;
        // menu leży nad wszystkimi oknami, więc Escape zamyka najpierw je, a nie okno pod spodem
        if (overlayStackRef.current.ctx) {
          e.preventDefault();
          e.stopPropagation();
          setCtxMenu(null);
          return;
        }
        // pola w tych oknach nie obsługują Escape same, a nazwa kolekcji jest wypełniona od razu
        if (escapeTopModal() || clearSelection()) {
          e.preventDefault();
          e.stopPropagation();
          return;
        }
        if (typing && (e.target as HTMLInputElement | null)?.value) return;
        if (overlayStackRef.current.queue) setQueueOpen(false);
        else if (typing || !escapePlayerRef.current()) return;
        e.preventDefault();
        e.stopPropagation();
        return;
      }
      const ctrlA = (e.ctrlKey || e.metaKey) && !e.altKey && e.code === 'KeyA';
      if (ctrlA && !typing && selectAllRows()) e.preventDefault();
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [overlayStackRef, escapePlayerRef, setQueueOpen, setCtxMenu]);

  const runRef = useLatest((action: KeyAction) => {
    switch (action) {
      case 'palette':
        return setPaletteOpen(true);
      case 'search':
      case 'find': {
        // otwarta lista ma własne szukanie i to ono odpowiada na Ctrl+F; „/” zawsze szuka w YouTube Music
        const here =
          action === 'find' && document.querySelector<HTMLInputElement>('input[data-find]');
        const input = here || searchInputRef.current;
        input?.focus();
        return input?.select();
      }
      case 'recognize':
        return void invoke('recognize_toggle');
      case 'now-playing':
        if (activeTab === 'player') leavePlayer();
        else if (player.currentTrack) openPlayer();
        return;
      case 'queue':
        return setQueueOpen((v) => !v);
      case 'fullscreen':
        return toggleCinema();
      case 'mini-player':
        return plugins.togglePlugin('mini-player');
      case 'settings':
        return openSettings(undefined, undefined, true);
      case 'zoom-in':
        return stepZoom(1);
      case 'zoom-out':
        return stepZoom(-1);
      case 'zoom-reset':
        return setZoom(1);
      case 'nerd-stats':
        return setNerdOpen((v) => !v);
      case 'shortcuts':
        return setKeysOpen(true);
      default:
        return hotkeyActionRef.current?.(action);
    }
  });
  const paletteOpenRef = useLatest(paletteOpen);
  const runAction = useCallback((action: KeyAction) => runRef.current(action), [runRef]);

  // faza bąbelkowania: suwak, lista albo pole nagrywania skrótu biorą swój klawisz pierwsze
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // paleta doczytuje się chwilę, a litery wpisywane już do niej uruchamiałyby akcje
      const action = modalOpen() || paletteOpenRef.current ? null : keyAction(e);
      if (action) runAction(action);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [runAction, paletteOpenRef]);

  return { openSettingsRef, runAction };
}
