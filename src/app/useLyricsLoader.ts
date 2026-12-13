import { useCallback, useEffect, useEffectEvent } from 'react';
import { getLyrics, getWatchRelated, type Track } from '../api/youtube';
import type { Language } from '../i18n';
import { setActiveLyricLine } from '../lyrics/active';
import { clearLyricsCache, lyricsUnreachable, retryUnreachable } from '../lyrics/fetch';
import { saveLyricsFix } from '../lyrics/fixes';
import { lyricsSourcesKey } from '../lyrics/prefs';
import { pluginManager } from '../plugins';
import type { CastState } from './useCastState';
import type { LyricsState } from './useLyricsState';
import type { PlayerState } from './usePlayerState';

interface LyricsLoaderDeps {
  player: PlayerState;
  castState: CastState;
  lyricsState: LyricsState;
  lang: Language;
  pluginStates: Record<string, boolean>;
}

export function useLyricsLoader({
  player,
  castState,
  lyricsState,
  lang,
  pluginStates,
}: LyricsLoaderDeps) {
  const {
    lyricsProviderRef,
    lastHydrateKeyRef,
    lyricsReqIdRef,
    lyricsRetryRef,
    setLyricsLoading,
    setLyrics,
    lyricsRef,
    activeLyricLineRef,
    setLyricsSearchFor,
    relatedReqIdRef,
    setRelatedLoading,
    setRelatedFailed,
    setRelated,
    panelTab,
    lyricsSyncOffsetRef,
    lyricsProvider,
    lyricsPrefs,
    lyricsUpgradeOn,
  } = lyricsState;
  const { durationRef, currentTrack, currentTrackIdRef } = player;
  const { playbackTime } = castState;

  const hydratePanels = useCallback(
    (track: Track) => {
      const provider = lyricsProviderRef.current;
      const smart = pluginManager.isEnabled('smart-lyrics');
      lastHydrateKeyRef.current = `${track.id}|${provider}|${lang}|${smart}|${lyricsSourcesKey()}`;
      const reqId = ++lyricsReqIdRef.current;
      lyricsRetryRef.current?.();
      lyricsRetryRef.current = null;
      setLyricsLoading(true);
      setLyrics(null);
      lyricsRef.current = null;
      activeLyricLineRef.current = -1;
      setActiveLyricLine(-1);
      const lyricsTrack =
        !track.durationSec && durationRef.current > 0
          ? { ...track, durationSec: durationRef.current }
          : track;
      // bez sieci tekst wraca sam, gdy źródła znów odpowiedzą, a nie dopiero przy następnym utworze
      const keepAsking = () => {
        lyricsRetryRef.current = retryUnreachable(
          () => getLyrics(lyricsTrack, lang, provider),
          (res) => {
            if (reqId === lyricsReqIdRef.current) setLyrics(res);
          }
        );
      };
      getLyrics(lyricsTrack, lang, provider, (plain) => {
        if (reqId !== lyricsReqIdRef.current) return;
        setLyrics(plain);
        setLyricsLoading(false);
      })
        .then((data) => {
          if (reqId !== lyricsReqIdRef.current) return;
          setLyrics(data);
          setLyricsLoading(false);
          if (lyricsUnreachable(data)) keepAsking();
        })
        .catch(() => {
          if (reqId !== lyricsReqIdRef.current) return;
          setLyrics(null);
          setLyricsLoading(false);
          keepAsking();
        });
    },
    [
      lyricsProviderRef,
      lastHydrateKeyRef,
      lang,
      lyricsReqIdRef,
      lyricsRetryRef,
      setLyricsLoading,
      setLyrics,
      lyricsRef,
      activeLyricLineRef,
      durationRef,
    ]
  );

  const searchLyrics = useCallback(
    async (title: string, artist: string) => {
      const track = currentTrack;
      if (!track) return;
      saveLyricsFix(track.id, {
        title: title === track.title ? undefined : title,
        artist: artist === track.artist ? undefined : artist,
      });
      setLyricsSearchFor(null);
      setLyricsLoading(true);
      // pamięć podręczna liczy się po id utworu, więc oddałaby wynik dla starego tytułu
      await clearLyricsCache();
      if (currentTrackIdRef.current === track.id) hydratePanels(track);
    },
    [currentTrack, currentTrackIdRef, hydratePanels, setLyricsLoading, setLyricsSearchFor]
  );

  const fetchRelatedForTrack = useCallback(
    (track: Track) => {
      const relReqId = ++relatedReqIdRef.current;
      setRelatedLoading(true);
      setRelatedFailed(false);
      setRelated(null);
      getWatchRelated(track.id, lang)
        .then((data) => {
          if (relReqId !== relatedReqIdRef.current) return;
          setRelated(data);
          setRelatedLoading(false);
        })
        .catch(() => {
          if (relReqId !== relatedReqIdRef.current) return;
          setRelated(null);
          setRelatedFailed(true);
          setRelatedLoading(false);
        });
    },
    [lang, relatedReqIdRef, setRelated, setRelatedFailed, setRelatedLoading]
  );

  const fetchRelatedForCurrent = useEffectEvent(() => {
    if (currentTrack) fetchRelatedForTrack(currentTrack);
  });
  useEffect(() => {
    if (panelTab === 'related') fetchRelatedForCurrent();
  }, [panelTab, currentTrack?.id, fetchRelatedForTrack]);

  const getLyricProgress = useCallback(
    () => playbackTime() + lyricsSyncOffsetRef.current / 1000,
    [lyricsSyncOffsetRef, playbackTime]
  );

  const rehydrateCurrent = useEffectEvent(() => {
    if (!currentTrack) return;
    const smart = pluginManager.isEnabled('smart-lyrics');
    const key = `${currentTrack.id}|${lyricsProvider}|${lang}|${smart}|${lyricsSourcesKey()}`;
    if (lastHydrateKeyRef.current === key) return;
    hydratePanels(currentTrack);
  });
  // wyłączenie Smart Lyrics ma od razu poprawić złe dopasowanie bieżącej piosenki
  const smartLyricsOn = pluginStates['smart-lyrics'];
  useEffect(() => {
    lyricsProviderRef.current = lyricsProvider;
    rehydrateCurrent();
  }, [lyricsProvider, lang, smartLyricsOn, lyricsProviderRef]);
  // seria kliknięć ▲▼ w ustawieniach pobiera tekst bieżącej piosenki raz, nie przy każdym kliknięciu
  useEffect(() => {
    const id = window.setTimeout(rehydrateCurrent, 600);
    return () => window.clearTimeout(id);
  }, [lyricsPrefs, lyricsUpgradeOn]);

  return { hydratePanels, searchLyrics, fetchRelatedForTrack, getLyricProgress };
}

export type LyricsLoader = ReturnType<typeof useLyricsLoader>;
