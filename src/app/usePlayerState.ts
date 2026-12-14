import { useRef, useState } from 'react';
import type { Track } from '../api/youtube';
import { createAudio, isRestoredUi, type PlayerAudio } from '../audio/engine';
import { useLatest } from '../hooks/useLatest';
import { startupLoopMode, startupMuted } from '../plugins/rememberSession';
import { startupVolume } from '../plugins/rememberVolume';
import type { LoopMode } from '../types/views';
import { live } from '../utils/live';

export function usePlayerState() {
  const [currentTrack, setCurrentTrack] = useState<Track | null>(null);
  const [queue, setQueue] = useState<Track[]>([]);
  const [queueIndex, setQueueIndex] = useState(0);
  const [playingFrom, setPlayingFrom] = useState<string | null>(null);
  const trackSwitchingRef = useRef(false);
  const [buffering] = useState(() => live<boolean>(false));

  const audioRef = useRef<PlayerAudio | null>(null);
  const loadGenRef = useRef(0);
  const streamFailStreakRef = useRef(0);
  const streamErrorRetryRef = useRef<string | null>(null);
  const streamAltTriedRef = useRef<string | null>(null);
  const playingFromIdRef = useRef<string | null>(null);
  const progressRef = useRef(0);
  const audioDurationTrackIdRef = useRef<string | null>(null);
  const playingAlbumRef = useRef(false);
  const forceBlendRef = useRef(false);
  const prerollForRef = useRef<string | null>(null);
  const streamCacheRef = useRef<Map<string, { url: string; ts: number }>>(new Map());
  const preloadDoneRef = useRef(new Set<string>());
  // trzy wartości zmieniają się w trakcie utworu, więc nie mogą renderować całego App
  const [playing] = useState(() => live<boolean>(false));
  const [duration] = useState(() => live<number>(0));
  // oba ustawia PlaybackEffects
  const isPlayingRef = useRef(false);
  const durationRef = useRef(0);
  const [volume, setVolume] = useState(() => startupVolume() ?? 0.8);
  // okno odbudowane z zasobnika bierze wyciszenie z grającego silnika, nie z zapisu
  const [isMuted, setIsMuted] = useState(() => !isRestoredUi() && startupMuted());
  const [loopMode, setLoopMode] = useState<LoopMode>(startupLoopMode);
  const [shuffleOn, setShuffleOn] = useState(false);
  const originalQueueRef = useRef<Track[] | null>(null);
  const shuffleOnRef = useLatest(shuffleOn);
  // trzeci stan przycisku losowania: między utwory listy wchodzą propozycje
  const [mixOn, setMixOn] = useState(false);
  const mixOnRef = useLatest(mixOn);
  const playHistoryRef = useRef<string[]>([]);
  const autoFadeTrackRef = useRef<string | null>(null);
  const autoFadePendingRef = useRef(false);
  const lastAutoFadeAtRef = useRef(0);
  const volumeRef = useLatest(volume);
  const currentTrackIdRef = useLatest<string | null>(currentTrack?.id ?? null);
  const loopModeRef = useLatest<LoopMode>(loopMode);

  if (!audioRef.current) {
    audioRef.current = createAudio();
    audioRef.current.volume = volume;
    if (isMuted) audioRef.current.muted = true;
  }
  const audio = audioRef.current;
  const queueRef = useLatest<Track[]>(queue);
  const queueIndexRef = useLatest(queueIndex);
  const playingFromRef = useLatest<string | null>(playingFrom);

  const collectionReqRef = useRef(0);

  /** Nowe dane utworu (po zmianie tagów w pliku) tam, gdzie już stoi: w kolejce i w odtwarzaczu. */
  const retag = (to: Track) => {
    const fresh = (x: Track) =>
      x.id === to.id ? { ...x, title: to.title, artist: to.artist, album: to.album } : x;
    setQueue((q) => q.map(fresh));
    setCurrentTrack((x) => x && fresh(x));
    originalQueueRef.current = originalQueueRef.current?.map(fresh) ?? null;
  };

  return {
    retag,
    currentTrack,
    setCurrentTrack,
    queue,
    setQueue,
    queueIndex,
    setQueueIndex,
    playingFrom,
    setPlayingFrom,
    trackSwitchingRef,
    buffering,
    setBuffering: buffering.set,
    audioRef,
    loadGenRef,
    streamFailStreakRef,
    streamErrorRetryRef,
    streamAltTriedRef,
    playingFromIdRef,
    progressRef,
    audioDurationTrackIdRef,
    playingAlbumRef,
    forceBlendRef,
    prerollForRef,
    streamCacheRef,
    preloadDoneRef,
    playing,
    setIsPlaying: playing.set,
    duration,
    setDuration: duration.set,
    volume,
    setVolume,
    isMuted,
    setIsMuted,
    loopMode,
    setLoopMode,
    shuffleOn,
    setShuffleOn,
    originalQueueRef,
    shuffleOnRef,
    mixOn,
    setMixOn,
    mixOnRef,
    playHistoryRef,
    autoFadeTrackRef,
    autoFadePendingRef,
    lastAutoFadeAtRef,
    volumeRef,
    isPlayingRef,
    durationRef,
    currentTrackIdRef,
    loopModeRef,
    audio,
    queueRef,
    queueIndexRef,
    playingFromRef,
    collectionReqRef,
  };
}

export type PlayerState = ReturnType<typeof usePlayerState>;
