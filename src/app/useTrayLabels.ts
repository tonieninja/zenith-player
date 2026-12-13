import { useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { type Language, translations } from '../i18n';

interface TrayLabelsDeps {
  lang: Language;
}

export function useTrayLabels({ lang }: TrayLabelsDeps) {
  useEffect(() => {
    document.documentElement.lang = lang;
    const tt = translations[lang];
    // bez zasobnika (część pulpitów Linuksa) etykiet nie ma gdzie ustawić, a odrzucenie tylko śmieciło w logu
    void invoke('set_tray_labels', {
      play: tt.trayPlayPause,
      prev: tt.hkAction_prev,
      next: tt.trayNext,
      like: tt.trayLike,
      private: tt.privateSession,
      show: tt.trayShow,
      quit: tt.trayQuit,
      sleepMins: tt.sleepStopsIn,
      sleepTrack: tt.sleepStopsAfterTrack,
      sleepQueue: tt.sleepStopsAtQueueEnd,
    }).catch(() => undefined);
  }, [lang]);
}
