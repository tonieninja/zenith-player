import { type RefObject, useEffect } from 'react';
import { listen } from '@tauri-apps/api/event';
import type { RelayEvent } from '../api/relay';
import { pushToast } from '../components/Toast';
import { type Language, translations } from '../i18n';

interface RelayCommandsDeps {
  langRef: RefObject<Language>;
}

export function useRelayCommands({ langRef }: RelayCommandsDeps) {
  useEffect(() => {
    const un = listen<RelayEvent>('zenith-relay', ({ payload: p }) => {
      const tr = translations[langRef.current];
      if (p.kind === 'sent')
        pushToast(
          tr.handoffSent.replace('{device}', () => p.device),
          'success'
        );
      else if (p.kind === 'noanswer')
        pushToast(
          tr.handoffNoAnswer.replace('{device}', () => p.device),
          'error'
        );
      else if (p.kind === 'clock')
        pushToast(
          tr.relayClockOff.replace('{min}', () => String(Math.abs(p.minutes ?? 0))),
          'error'
        );
    });
    return () => void un.then((f) => f());
  }, [langRef]);
}
