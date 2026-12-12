import { useCallback, useEffect, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';

const IDLE_MS = 3000;

/** Tryb pełnoekranowy odtwarzacza; `idle` znaczy, że mysz stoi i pasek z kursorem mają zniknąć. */
export function useCinema(available: boolean) {
  const [on, setOn] = useState(false);
  const [idle, setIdle] = useState(false);

  const setCinema = useCallback((next: boolean) => {
    setOn(next);
    void getCurrentWindow()
      .setFullscreen(next)
      .catch(() => undefined);
  }, []);

  useEffect(() => {
    if (on && !available) setCinema(false);
  }, [on, available, setCinema]);

  // pełny ekran potrafi zamknąć sam system (zielony przycisk na Macu, skrót menedżera okien)
  useEffect(() => {
    if (!on) return;
    const win = getCurrentWindow();
    let seen = false;
    const off = win.onResized(() => {
      void win.isFullscreen().then(
        (full) => {
          if (full) seen = true;
          else if (seen) setOn(false);
        },
        () => undefined
      );
    });
    return () => void off.then((f) => f()).catch(() => undefined);
  }, [on]);

  useEffect(() => {
    if (!on) return;
    let timer: number;
    const rest = () => {
      // pasek pod kursorem, otwarte menu i przycisk wybrany klawiaturą muszą zostać na ekranie
      if (document.querySelector('.player-bar:is(:hover, :has(:focus-visible)), .zen-popover.open'))
        timer = window.setTimeout(rest, IDLE_MS);
      else setIdle(true);
    };
    const wake = () => {
      window.clearTimeout(timer);
      setIdle(false);
      timer = window.setTimeout(rest, IDLE_MS);
    };
    wake();
    window.addEventListener('pointermove', wake);
    window.addEventListener('keydown', wake);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener('pointermove', wake);
      window.removeEventListener('keydown', wake);
      setIdle(false);
    };
  }, [on]);

  return { on, idle, setCinema };
}
