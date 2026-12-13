import { useCallback, useRef, useState } from 'react';
import { findVideoTwin, type Track } from '../api/youtube';
import { pushToast } from '../components/Toast';
import { useLatest } from '../hooks/useLatest';
import { currentLang, type Strings } from '../i18n';
import { pluginManager } from '../plugins';
import { knownDurationSec } from '../utils/playback';
import type { PlayerState } from './usePlayerState';

interface MusicVideoDeps {
  player: PlayerState;
  t: Strings;
  pluginStates: Record<string, boolean>;
  loadTrack: (
    track: Track,
    autoPlay?: boolean,
    fadeSeconds?: number,
    startAt?: number,
    adopt?: boolean
  ) => Promise<void>;
}

export function useMusicVideo({ player, t, pluginStates, loadTrack }: MusicVideoDeps) {
  const {
    currentTrack,
    setQueue,
    progressRef,
    originalQueueRef,
    isPlayingRef,
    durationRef,
    currentTrackIdRef,
    queueRef,
    queueIndexRef,
  } = player;
  const musicVideoOn = pluginStates['music-video'];
  const [coverVideoShown, setCoverVideoShown] = useState(false);
  // '' to brak prośby; id utworu, dla którego ręcznie wybrano wideo, dopóki obraz się nie pokaże
  const [videoWanted, setVideoWanted] = useState('');
  const [noPictureId, setNoPictureId] = useState('');
  const videoSwapRef = useRef<{ video: string; song: Track } | null>(null);
  const swapVersion = (to: Track) => {
    const at = queueIndexRef.current;
    const from = queueRef.current[at];
    if (!from || from.id !== currentTrackIdRef.current) return;
    const swap = (list: Track[]) => list.map((x) => (x === from ? to : x));
    const next = queueRef.current.slice();
    next[at] = to;
    queueRef.current = next;
    setQueue(next);
    if (originalQueueRef.current) originalQueueRef.current = swap(originalQueueRef.current);
    // teledysk ma zwykle własny wstęp, więc miejsce przenosi się tylko przy tej samej długości
    const same = Math.abs(knownDurationSec(to) - durationRef.current) <= 3;
    void loadTrack(to, isPlayingRef.current, undefined, same ? progressRef.current : 0);
  };
  const swapToVideoRef = useLatest(async (song: Track) => {
    const video = await findVideoTwin(song, currentLang()).catch(() => undefined);
    if (song.id !== currentTrackIdRef.current) return;
    if (!video) {
      setVideoWanted('');
      pushToast(t.noMusicVideo, 'info');
      return;
    }
    videoSwapRef.current = { video: video.id, song };
    setVideoWanted(video.id);
    swapVersion(video);
  });
  const noPictureRef = useLatest((id: string) => {
    setNoPictureId(id);
    if (!currentTrack || currentTrack.id !== id || videoWanted !== id) return;
    // znaleziony film też bywa nieruchomą okładką; drugie szukanie kręciłoby się w kółko
    if (videoSwapRef.current?.video === id) {
      setVideoWanted('');
      pushToast(t.noMusicVideo, 'info');
    } else void swapToVideoRef.current(currentTrack);
  });
  const onNoPicture = useCallback((id: string) => noPictureRef.current(id), [noPictureRef]);
  const chooseVideo = () => {
    if (!currentTrack || coverVideoShown || videoWanted === currentTrack.id) return;
    if (!musicVideoOn) pluginManager.setEnabled('music-video', true);
    setVideoWanted(currentTrack.id);
    if (noPictureId === currentTrack.id) void swapToVideoRef.current(currentTrack);
  };
  const chooseAudio = () => {
    pluginManager.setEnabled('music-video', false);
    setVideoWanted('');
    const back = videoSwapRef.current;
    videoSwapRef.current = null;
    if (back && back.video === currentTrack?.id) swapVersion(back.song);
  };
  const videoBusy = !coverVideoShown && !!currentTrack && videoWanted === currentTrack.id;
  const videoMode = musicVideoOn && (coverVideoShown || videoBusy);

  return {
    musicVideoOn,
    coverVideoShown,
    setCoverVideoShown,
    videoWanted,
    onNoPicture,
    chooseVideo,
    chooseAudio,
    videoBusy,
    videoMode,
  };
}

export type MusicVideo = ReturnType<typeof useMusicVideo>;
