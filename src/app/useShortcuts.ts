import { type RefObject, useEffect } from 'react';
import { escapeTopModal, modalOpen } from '../components/ui/ModalOverlay';
import { useLatest } from '../hooks/useLatest';
import { clearSelection, selectAllRows } from '../hooks/useSelection';
import { isTypingEvent } from '../utils/dom';
import type { Dialogs } from './useDialogs';
import type { HistoryNav } from './useHistoryNav';
import type { Navigation } from './useNavigation';

interface ShortcutsDeps {
  pageHistory: HistoryNav;
  searchInputRef: RefObject<HTMLInputElement | null>;
  dialogs: Dialogs;
  nav: Navigation;
  cinema: { on: boolean; idle: boolean; setCinema: (next: boolean) => void };
  toggleCinema: () => void;
}

export function useShortcuts({
  pageHistory,
  searchInputRef,
  dialogs,
  nav,
  cinema,
  toggleCinema,
}: ShortcutsDeps) {
  const { leavePlayer } = pageHistory;
  const { openSettings, activeTab } = nav;
  const {
    npOpen,
    plEdit,
    fdEdit,
    queueOpen,
    ctxMenu,
    setCtxMenu,
    setNpOpen,
    setPlEdit,
    setFdEdit,
    setQueueOpen,
    setNerdOpen,
  } = dialogs;
  const openSettingsRef = useLatest(openSettings);
  const toggleCinemaRef = useLatest(toggleCinema);
  // Escape cofa o jeden krok: z pełnego ekranu do odtwarzacza, z odtwarzacza na poprzednią stronę
  const escapePlayerRef = useLatest((): boolean => {
    if (cinema.on) cinema.setCinema(false);
    else if (activeTab === 'player') leavePlayer();
    else return false;
    return true;
  });
  const overlayStackRef = useLatest({
    np: npOpen,
    plEdit: plEdit !== null,
    fdEdit: fdEdit !== null,
    queue: queueOpen,
    ctx: ctxMenu !== null,
  });
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = isTypingEvent(e);
      if (e.key === 'Escape') {
        if (document.querySelector('.zen-select.open, .zen-popover.open')) return;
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
        const open = overlayStackRef.current;
        if (open.np) setNpOpen(false);
        else if (open.plEdit) setPlEdit(null);
        else if (open.fdEdit) setFdEdit(null);
        else if (open.queue) setQueueOpen(false);
        else if (typing || !escapePlayerRef.current()) return;
        e.preventDefault();
        e.stopPropagation();
        return;
      }
      if (
        (e.ctrlKey || e.metaKey) &&
        !e.altKey &&
        e.code === 'KeyA' &&
        !typing &&
        selectAllRows()
      ) {
        e.preventDefault();
        return;
      }
      if (e.key === 'F11' && !e.repeat) {
        e.preventDefault();
        if (!modalOpen()) toggleCinemaRef.current();
        return;
      }
      // Shift+I jak statystyki w mpv; sama litera przełączałaby nakładkę przy przypadkowym wciśnięciu
      const plain = !e.ctrlKey && !e.metaKey && !e.altKey && !typing;
      if (plain && e.shiftKey && e.code === 'KeyI' && !e.repeat) {
        e.preventDefault();
        setNerdOpen((v) => !v);
        return;
      }
      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key === ',') {
        if (overlayStackRef.current.np || modalOpen()) return;
        e.preventDefault();
        openSettingsRef.current(undefined, undefined, true);
        return;
      }
      const findCombo = (e.ctrlKey || e.metaKey) && !e.altKey && e.code === 'KeyF';
      const slash = e.key === '/' && !e.ctrlKey && !e.metaKey && !e.altKey && !typing;
      if (findCombo || slash) {
        const open = overlayStackRef.current;
        if (open.np || modalOpen()) return;
        e.preventDefault();
        // otwarta lista ma własne szukanie i to ono odpowiada na Ctrl+F; „/” zawsze szuka w YouTube Music
        const here = findCombo && document.querySelector<HTMLInputElement>('input[data-find]');
        const input = here || searchInputRef.current;
        if (input) {
          input.focus();
          input.select();
        }
      }
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [
    overlayStackRef,
    openSettingsRef,
    toggleCinemaRef,
    escapePlayerRef,
    setNpOpen,
    setPlEdit,
    setFdEdit,
    setQueueOpen,
    setCtxMenu,
    setNerdOpen,
    searchInputRef,
  ]);

  return { openSettingsRef };
}
