import { type RefObject, useCallback, useRef, useState } from 'react';
import { getRadioChips, getRadioTracks } from '../api/youtube';
import type { RadioState } from '../components/queue/RadioChips';
import { pushToast } from '../components/Toast';
import { useLatest } from '../hooks/useLatest';
import { type Language, translations } from '../i18n';
import { replaceUpcoming } from '../utils/playback';
import type { PlayerState } from './usePlayerState';

interface RadioDeps {
  player: PlayerState;
  langRef: RefObject<Language>;
}

export function useRadio({ player, langRef }: RadioDeps) {
  const { setQueue, queueRef, queueIndexRef, collectionReqRef } = player;
  // przełączniki należą do swojej kolejki; licznik odrzuca odpowiedź, która przyszła po jej zmianie
  const [radio, setRadio] = useState<RadioState | null>(null);
  const radioRef = useLatest(radio);
  const radioGenRef = useRef(0);
  const resetRadio = useCallback(() => {
    ++radioGenRef.current;
    setRadio(null);
  }, []);
  const loadRadioChips = useCallback(
    (videoId: string, playlistId: string) => {
      const gen = radioGenRef.current;
      void getRadioChips(videoId, playlistId, langRef.current).then(
        (chips) => {
          if (!chips.length || gen !== radioGenRef.current) return;
          const active = Math.max(
            0,
            chips.findIndex((c) => c.selected)
          );
          setRadio({ chips, active, busy: null, tuned: false });
        },
        () => undefined
      );
    },
    [langRef]
  );
  const tuneRadio = useCallback(
    (i: number) => {
      const r = radioRef.current;
      const chip = r?.chips[i];
      const cur = queueRef.current[queueIndexRef.current];
      if (!r || !chip || !cur || r.busy !== null || i === r.active) return;
      const gen = radioGenRef.current;
      setRadio({ ...r, busy: i });
      void getRadioTracks(cur.id, langRef.current, false, chip)
        .catch(() => [])
        .then((list) => {
          if (gen !== radioGenRef.current) return;
          if (!list.length) {
            setRadio((s) => s && { ...s, busy: null });
            pushToast(translations[langRef.current].radioTuneFailed, 'error');
            return;
          }
          // reszta miksu, która jeszcze się wczytuje, nie może dokleić się za dostrojonym radiem
          ++collectionReqRef.current;
          const next = replaceUpcoming(queueRef.current, queueIndexRef.current, list);
          queueRef.current = next;
          setQueue(next);
          setRadio((s) => s && { ...s, active: i, busy: null, tuned: true });
        });
    },
    [radioRef, queueRef, queueIndexRef, langRef, collectionReqRef, setQueue]
  );

  return { radio, radioRef, resetRadio, loadRadioChips, tuneRadio };
}

export type RadioQueue = ReturnType<typeof useRadio>;
