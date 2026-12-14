import { type RefObject, useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { openUrl } from '@tauri-apps/plugin-opener';
import type { Track } from '../api/youtube';
import { isNativeAudio } from '../audio/engine';
import { pushToast } from '../components/Toast';
import { useLatest } from '../hooks/useLatest';
import { errorText, type Language, type Strings, translations } from '../i18n';
import {
  getKaraokeModel,
  getVocalLevel,
  type KaraokeEvent,
  karaokeGpu,
  karaokeInstall,
  karaokeSet,
  karaokeStatus,
  useKaraokeModel,
  VOCALS_OFF_KEY,
} from '../plugins/karaoke';
import type { CastState } from './useCastState';
import type { PlayerState } from './usePlayerState';

interface KaraokeDeps {
  player: PlayerState;
  castState: CastState;
  langRef: RefObject<Language>;
  t: Strings;
  loadTrackRef: RefObject<
    (
      track: Track,
      autoPlay?: boolean,
      fadeSeconds?: number,
      startAt?: number,
      adopt?: boolean
    ) => Promise<void>
  >;
}

export function useKaraoke({ player, castState, langRef, t, loadTrackRef }: KaraokeDeps) {
  const { currentTrack, queue, queueIndex, progressRef, isPlayingRef, currentTrackIdRef } = player;
  const { cast, castActiveRef } = castState;
  const [vocalsOff, setVocalsOff] = useState(() => localStorage.getItem(VOCALS_OFF_KEY) === '1');
  const [vocalLevel, setVocalLevel] = useState(getVocalLevel);
  const [karaokeJob, setKaraokeJob] = useState<{ id: string; pct: number } | null>(null);
  const karaokeOn = vocalsOff && isNativeAudio();
  const karaokeOnRef = useLatest(karaokeOn);
  // stan z poprzedniej sesji to nie przełączenie: silnik i tak otwiera utwory już z właściwym źródłem
  const model = useKaraokeModel();
  const gpu = karaokeGpu.useValue();
  const karaokeWasRef = useRef({ on: karaokeOn, model });
  const casting = cast.status !== null;
  // bieżący i dwa następne: każdy liczy się około minuty, więc kolejny jest gotowy, zanim zagra
  const karaokeIds = (
    currentTrack && queue[queueIndex]?.id !== currentTrack.id
      ? [currentTrack.id, ...queue.slice(queueIndex + 1, queueIndex + 3).map((x) => x.id)]
      : queue.slice(queueIndex, queueIndex + 3).map((x) => x.id)
  ).join(',');
  const reloadForKaraoke = useLatest(() => {
    if (!currentTrack || castActiveRef.current) return;
    void loadTrackRef.current(currentTrack, isPlayingRef.current, undefined, progressRef.current);
  });
  useEffect(() => {
    const was = karaokeWasRef.current;
    if (casting || (!karaokeOn && !was.on)) return;
    const ids = karaokeIds ? karaokeIds.split(',') : [];
    const changed = was.on !== karaokeOn || was.model !== model;
    karaokeWasRef.current = { on: karaokeOn, model };
    void karaokeSet(ids, { on: karaokeOn, level: vocalLevel, model, gpu })
      .then((ready) => {
        // silnik bierze wersję bez wokalu przy otwarciu źródła, więc grający utwór trzeba otworzyć od nowa
        if (changed && ids[0] && ready.includes(ids[0])) reloadForKaraoke.current();
      })
      .catch(() => undefined);
  }, [casting, karaokeOn, karaokeIds, vocalLevel, model, gpu, reloadForKaraoke]);
  useEffect(() => {
    const un = listen<KaraokeEvent>('zenith-karaoke', ({ payload: p }) => {
      if (p.kind === 'install') {
        const end = p.total === 0 || p.done >= p.total;
        setKaraokeJob(end ? null : { id: '', pct: Math.floor((p.done / p.total) * 100) });
        return;
      }
      if (p.id !== currentTrackIdRef.current) return;
      if (p.kind === 'progress') {
        // przerwane zadanie nie wysyła już zdarzenia, więc spóźniony postęp po wyłączeniu nie może wrócić
        if (karaokeOnRef.current) setKaraokeJob({ id: p.id, pct: Math.floor(p.value * 100) });
        return;
      }
      setKaraokeJob(null);
      if (!karaokeOnRef.current) return;
      if (p.kind === 'ready') reloadForKaraoke.current();
      else {
        const tr = translations[langRef.current];
        const vc = p.vc;
        if (vc)
          pushToast(
            tr.karaokeNeedsVc.replace('{arch}', () => vc.arch),
            'error',
            8000,
            {
              label: tr.karaokeVcDownload,
              labelKey: 'karaokeVcDownload',
              onClick: () => void openUrl(vc.url),
            }
          );
        else pushToast(tr.karaokeFailed, 'error');
      }
    });
    return () => void un.then((f) => f());
  }, [currentTrackIdRef, karaokeOnRef, langRef, reloadForKaraoke]);
  const toggleVocals = async () => {
    const next = !vocalsOff;
    if (next) {
      const st = await karaokeStatus().catch(() => null);
      if (!st?.supported) {
        pushToast(t.settingNotHere, 'error');
        return;
      }
      const model = getKaraokeModel();
      if (!st.models.find((m) => m.id === model)?.installed) {
        try {
          setKaraokeJob({ id: '', pct: 0 });
          await karaokeInstall(model);
        } catch (e) {
          pushToast(errorText(t, e), 'error');
          return;
        } finally {
          setKaraokeJob(null);
        }
      }
    }
    if (!next) setKaraokeJob(null);
    localStorage.setItem(VOCALS_OFF_KEY, next ? '1' : '0');
    setVocalsOff(next);
  };

  return { vocalsOff, vocalLevel, setVocalLevel, karaokeJob, casting, toggleVocals };
}

export type KaraokeState = ReturnType<typeof useKaraoke>;
