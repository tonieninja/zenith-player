import { useEffect, useMemo, useRef, useState } from 'react';
import type { LyricsProvider, LyricsResult, RelatedResult } from '../api/youtube';
import { useLatest } from '../hooks/useLatest';
import { enabledSources, lyricsUpgrade, useLyricsPrefs } from '../lyrics/prefs';
import { getLyricsSyncOffset } from '../plugins/lyricsOverlay';
import type { PanelTab } from '../utils/uiSnapshot';

export function useLyricsState() {
  const [related, setRelated] = useState<RelatedResult | null>(null);
  const [relatedLoading, setRelatedLoading] = useState(false);
  const [relatedFailed, setRelatedFailed] = useState(false);
  const [panelTab, setPanelTab] = useState<PanelTab>('upnext');
  const [lyrics, setLyrics] = useState<LyricsResult | null>(null);
  const [lyricsLoading, setLyricsLoading] = useState(false);
  const [lyricsProvider, setLyricsProvider] = useState<LyricsProvider>('Auto');
  const lyricsProviderRef = useRef<LyricsProvider>('Auto');
  const lastHydrateKeyRef = useRef('');
  // id utworu, dla którego otwarto szukanie; po zmianie utworu pole samo znika
  const [lyricsSearchFor, setLyricsSearchFor] = useState<string | null>(null);
  const lyricsReqIdRef = useRef(0);
  const lyricsRetryRef = useRef<(() => void) | null>(null);
  const relatedReqIdRef = useRef(0);
  // linia tekstu i nakładki: lokalnie prowadzi je timeupdate, przy castowaniu pętla stanu telewizora
  const lyricsAtRef = useRef<(t: number) => void>(() => undefined);
  const overlayPluginsOnRef = useRef(false);
  const secondScreenLyricsRef = useRef(false);
  const activeLyricLineRef = useRef(-1);
  const lyricsSyncOffsetRef = useRef(getLyricsSyncOffset());
  const overlayMetaRef = useRef({
    trackId: '',
    title: '',
    artist: '',
    coverUrl: '',
    miniCover: '',
    syncedLen: 0,
    textLen: 0,
    provider: '',
  });
  const lyricsRef = useLatest<LyricsResult | null>(lyrics);

  const lyricsPrefs = useLyricsPrefs();
  const lyricsUpgradeOn = lyricsUpgrade.useValue();
  const lyricProviders = useMemo<LyricsProvider[]>(
    () => ['Auto', ...(lyrics?.ownFile ? (['File'] as const) : []), ...enabledSources(lyricsPrefs)],
    [lyricsPrefs, lyrics?.ownFile]
  );
  // wyłączone w ustawieniach źródło nie może dalej być wybrane ręcznie
  useEffect(() => {
    if (lyricsProvider !== 'File' && !lyricProviders.includes(lyricsProvider))
      setLyricsProvider('Auto');
  }, [lyricProviders, lyricsProvider]);

  return {
    related,
    setRelated,
    relatedLoading,
    setRelatedLoading,
    relatedFailed,
    setRelatedFailed,
    panelTab,
    setPanelTab,
    lyrics,
    setLyrics,
    lyricsLoading,
    setLyricsLoading,
    lyricsProvider,
    setLyricsProvider,
    lyricsProviderRef,
    lastHydrateKeyRef,
    lyricsSearchFor,
    setLyricsSearchFor,
    lyricsReqIdRef,
    lyricsRetryRef,
    relatedReqIdRef,
    lyricsAtRef,
    overlayPluginsOnRef,
    secondScreenLyricsRef,
    activeLyricLineRef,
    lyricsSyncOffsetRef,
    overlayMetaRef,
    lyricsRef,
    lyricsPrefs,
    lyricsUpgradeOn,
    lyricProviders,
  };
}

export type LyricsState = ReturnType<typeof useLyricsState>;
