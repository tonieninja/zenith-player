import {
  type Dispatch,
  type RefObject,
  type SetStateAction,
  useCallback,
  useEffect,
  useRef,
  useState,
} from 'react';
import type { Track } from '../api/youtube';
import type { PlayerAudio } from '../audio/engine';
import { useLatest } from '../hooks/useLatest';
import { pluginManager } from '../plugins';
import { saveRememberedVolume } from '../plugins/rememberVolume';
import { rampVolume } from '../plugins/smoothVolume';
import type { ViewTab } from '../types/views';
import { applyWheelVolume } from '../utils/dom';

interface VolumeDeps {
  currentTrack: Track | null;
  activeTab: ViewTab;
  setVolume: Dispatch<SetStateAction<number>>;
  isMuted: boolean;
  setIsMuted: Dispatch<SetStateAction<boolean>>;
  castActiveRef: RefObject<boolean>;
  castSetVolume: (volume: number) => void;
  shownVolume: number;
  shownMuted: boolean;
  volumeRef: RefObject<number>;
  audio: PlayerAudio;
}

export function useVolume({
  currentTrack,
  activeTab,
  setVolume,
  isMuted,
  setIsMuted,
  castActiveRef,
  castSetVolume,
  shownVolume,
  shownMuted,
  volumeRef,
  audio,
}: VolumeDeps) {
  const [coverVolHint, setCoverVolHint] = useState<number | null>(null);
  const coverVolHintTimer = useRef(0);
  const coverWheelRef = useRef<HTMLDivElement | null>(null);

  const setVolumeTo = useCallback(
    (ratio: number) => {
      if (castActiveRef.current) {
        castSetVolume(ratio);
        return;
      }
      setVolume(ratio);
      rampVolume(audio, ratio, pluginManager.isEnabled('smooth-volume'));
      saveRememberedVolume(ratio);
      if (isMuted && ratio > 0) {
        audio.muted = false;
        setIsMuted(false);
      }
    },
    [castActiveRef, setVolume, audio, isMuted, castSetVolume, setIsMuted]
  );

  const handleVolumeClick = useCallback(
    (e: React.MouseEvent<HTMLDivElement>) => {
      const rect = e.currentTarget.getBoundingClientRect();
      setVolumeTo(Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width)));
    },
    [setVolumeTo]
  );

  const volumeBlockRef = useRef<HTMLDivElement | null>(null);
  const volumeNowRef = useLatest(shownMuted ? 0 : shownVolume);
  const setVolumeToRef = useLatest(setVolumeTo);
  useEffect(() => {
    const el = volumeBlockRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const next = applyWheelVolume(volumeNowRef.current, e);
      if (next !== volumeNowRef.current) setVolumeToRef.current(next);
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  }, [setVolumeToRef, volumeNowRef]);

  const coverWheelHandler = useLatest((e: WheelEvent) => {
    if (castActiveRef.current) {
      const next = applyWheelVolume(volumeNowRef.current, e);
      if (next === volumeNowRef.current) return;
      setVolumeToRef.current(next);
      setCoverVolHint(Math.round(next * 100));
      window.clearTimeout(coverVolHintTimer.current);
      coverVolHintTimer.current = window.setTimeout(() => setCoverVolHint(null), 900);
      return;
    }
    // wspólny przelicznik: poziomy gest touchpada nie może podgłaśniać, a drobny krok to nie pełny skok
    const next = applyWheelVolume(volumeRef.current, e);
    if (next === volumeRef.current) return;
    setVolume(next);
    volumeRef.current = next;
    if (!audio.isCrossfading) {
      rampVolume(audio, next, pluginManager.isEnabled('smooth-volume'));
    } else {
      audio.volume = next;
    }
    saveRememberedVolume(next);
    setCoverVolHint(Math.round(next * 100));
    window.clearTimeout(coverVolHintTimer.current);
    coverVolHintTimer.current = window.setTimeout(() => setCoverVolHint(null), 900);
  });
  const hasTrack = Boolean(currentTrack);
  useEffect(() => {
    const el = coverWheelRef.current;
    if (!el) return;
    // React podpina onWheel jako pasywny, więc tylko natywny listener powstrzyma przewijanie widoku
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      coverWheelHandler.current(e);
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  }, [activeTab, hasTrack, coverWheelHandler]);

  return { coverVolHint, coverWheelRef, setVolumeTo, handleVolumeClick, volumeBlockRef };
}

export type VolumeControls = ReturnType<typeof useVolume>;
