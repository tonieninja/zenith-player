import { useCallback, useEffect } from 'react';
import { listen } from '@tauri-apps/api/event';
import { pluginManager } from '../plugins';
import { syncCloseToTray, TRAY_CLOSE_ASKED } from '../plugins/systemTray';
import { auxWindowExists } from '../utils/auxWindow';
import { installWindowOcclusionHandlers } from '../utils/windowOcclusion';
import { appWindow } from './shared';
import type { Dialogs } from './useDialogs';

interface WindowEventsDeps {
  dialogs: Dialogs;
}

export function useWindowEvents({ dialogs }: WindowEventsDeps) {
  const { setCloseAsk } = dialogs;

  useEffect(() => {
    const off = listen('zenith-close-ask', () => setCloseAsk(true));
    return () => void off.then((fn) => fn()).catch(() => undefined);
  }, [setCloseAsk]);

  const answerCloseAsk = useCallback(
    async (keep: boolean) => {
      setCloseAsk(false);
      localStorage.setItem(TRAY_CLOSE_ASKED, '1');
      if (!keep) {
        // zamknięcie poniżej musi już trafić na wyłączone chowanie, a setEnabled wysyła je bez czekania
        await syncCloseToTray(false);
        pluginManager.setEnabled('system-tray', false);
      }
      void appWindow.close();
    },
    [setCloseAsk]
  );

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void listen<string>('zenith-aux-window-closed', (e) => {
      pluginManager.markWindowClosed(e.payload);
    }).then((fn) => {
      unlisten = fn;
    });
    const onVisible = () => {
      if (document.visibilityState === 'visible')
        void pluginManager.reconcileWindows(auxWindowExists);
    };
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      unlisten?.();
      document.removeEventListener('visibilitychange', onVisible);
    };
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void appWindow
      .onFocusChanged(({ payload: focused }) => {
        pluginManager.notifyAppFocus(focused);
      })
      .then((fn) => {
        unlisten = fn;
      });
    return () => unlisten?.();
  }, []);

  useEffect(() => installWindowOcclusionHandlers(), []);

  return { answerCloseAsk };
}
