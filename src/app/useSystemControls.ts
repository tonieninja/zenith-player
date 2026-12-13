import { useEffect, useRef } from 'react';
import { chapterJump } from '../audio/marks';
import { pushToast } from '../components/Toast';
import { castCmd } from '../hooks/useCast';
import { pluginManager } from '../plugins';
import { registerAbLoopSink } from '../plugins/abLoop';
import { registerAutoPauseCallback } from '../plugins/autoPauseBlur';
import { registerDualSenseHandler } from '../plugins/dualSense';
import { registerKeyboardHandler, setupKeyboardShortcuts } from '../plugins/keyboardShortcuts';
import { registerMediaSessionHandlers, setMprisExtras } from '../plugins/mediaSession';
import { saveRememberedVolume } from '../plugins/rememberVolume';
import { registerSleepTimerCallback } from '../plugins/sleepTimer';
import { rampVolume } from '../plugins/smoothVolume';
import type { LoopMode } from '../types/views';
import type { CastState } from './useCastState';
import type { Controls } from './useControls';
import type { HistoryNav } from './useHistoryNav';
import type { PlayerState } from './usePlayerState';
import type { PluginStatesBag } from './usePluginStates';
import type { QueueModes } from './useQueueModes';
import type { SeekControls } from './useSeek';
import type { Sound } from './useSound';

interface SystemControlsDeps {
  plugins: PluginStatesBag;
  pageHistory: HistoryNav;
  seek: SeekControls;
  player: PlayerState;
  castState: CastState;
  modes: QueueModes;
  controls: Controls;
  sound: Sound;
}

export function useSystemControls({
  plugins,
  pageHistory,
  seek,
  player,
  castState,
  modes,
  controls,
  sound,
}: SystemControlsDeps) {
  const { pluginStates } = plugins;
  const { goBackRef, goForwardRef } = pageHistory;
  const { marksRef } = seek;
  const {
    isPlayingRef,
    audio,
    setIsPlaying,
    durationRef,
    progressRef,
    setLoopMode,
    volumeRef,
    setVolume,
    volume,
    loopMode,
    shuffleOn,
  } = player;
  const { togglePlayRef, playNextRef, playPrevRef, seekToRef, toggleMuteRef, toggleSaveRef } =
    controls;
  const { castActiveRef, castStatusRef, castSetVolume, playbackTime } = castState;
  const { toggleShuffleRef } = modes;
  const { applyRateRef, effects } = sound;
  const hotkeyActionRef = useRef<((action: string) => void) | null>(null);

  useEffect(() => {
    registerMediaSessionHandlers({
      play: () => {
        if (!isPlayingRef.current) void togglePlayRef.current();
      },
      pause: () => {
        if (isPlayingRef.current) void togglePlayRef.current();
      },
      next: () => playNextRef.current(),
      prev: () => playPrevRef.current(),
      seek: (t) => seekToRef.current(t),
    });
  }, [isPlayingRef, playNextRef, playPrevRef, seekToRef, togglePlayRef]);

  useEffect(() => {
    registerSleepTimerCallback(() => {
      if (castActiveRef.current) castCmd('pause');
      audio.pause();
      setIsPlaying(false);
    });
    registerAbLoopSink((a, b) => audio.setLoop(a, b));
    registerAutoPauseCallback(() => {
      if (isPlayingRef.current) {
        if (castActiveRef.current) castCmd('pause');
        audio.pause();
        setIsPlaying(false);
      }
    });
    const onHotkey = (action: string) => {
      if (action === 'toggle-play') togglePlayRef.current();
      else if (action === 'next') playNextRef.current();
      else if (action === 'prev') playPrevRef.current();
      else if (action === 'seek-forward')
        seekToRef.current(Math.min(durationRef.current, progressRef.current + 10));
      else if (action === 'seek-back') seekToRef.current(Math.max(0, progressRef.current - 10));
      else if (action === 'next-chapter' || action === 'prev-chapter') {
        const dir = action === 'next-chapter' ? 1 : -1;
        const to = chapterJump(marksRef.current?.chapters ?? [], progressRef.current, dir);
        if (!to) return;
        seekToRef.current(to.t);
        pushToast(to.title, 'info', 2000);
      } else if (action === 'volume-up') applyVolume(volumeBase() + 0.05);
      else if (action === 'volume-down') applyVolume(volumeBase() - 0.05);
      else if (action === 'mute') toggleMuteRef.current();
      else if (action === 'nav-back') goBackRef.current();
      else if (action === 'nav-forward') goForwardRef.current();
      else if (action === 'like') toggleSaveRef.current();
      else if (action === 'toggle-shuffle') toggleShuffleRef.current();
      else if (action === 'loop:off' || action === 'loop:all' || action === 'loop:one')
        setLoopMode(action.slice(5) as LoopMode);
      else if (action.startsWith('seek:')) {
        // wartości z MPRIS (panel multimediów systemu) przychodzą jako tekst
        const t = Number(action.slice(5));
        if (Number.isFinite(t) && t >= 0) seekToRef.current(Math.min(t, durationRef.current || t));
      } else if (action.startsWith('volume:')) {
        const v = Number(action.slice(7));
        if (Number.isFinite(v)) applyVolume(v);
      } else if (action.startsWith('rate:')) applyRateRef.current(Number(action.slice(5)));
    };
    const volumeBase = () =>
      (castActiveRef.current ? castStatusRef.current?.volume : undefined) ?? volumeRef.current;
    const applyVolume = (raw: number) => {
      const v = Math.min(1, Math.max(0, raw));
      if (castActiveRef.current) return castSetVolume(v);
      setVolume(v);
      rampVolume(audio, v, pluginManager.isEnabled('smooth-volume'));
      saveRememberedVolume(v);
    };
    hotkeyActionRef.current = onHotkey;
    registerKeyboardHandler(onHotkey);
  }, [
    applyRateRef,
    audio,
    castActiveRef,
    castSetVolume,
    castStatusRef,
    durationRef,
    goBackRef,
    goForwardRef,
    isPlayingRef,
    marksRef,
    playNextRef,
    playPrevRef,
    progressRef,
    seekToRef,
    setIsPlaying,
    setLoopMode,
    setVolume,
    toggleMuteRef,
    togglePlayRef,
    toggleSaveRef,
    toggleShuffleRef,
    volumeRef,
  ]);

  useEffect(() => {
    return setupKeyboardShortcuts(pluginManager.isEnabled('keyboard-shortcuts'));
  }, [pluginStates]);

  // pozycja idzie świeża, bo plugin pamięta ją tylko z ostatniej zmiany utworu albo pauzy
  // przeciąganie głośności to ~60 zmian na sekundę, a każda to IPC do SMTC albo nowy wątek D-Bus
  useEffect(() => {
    const id = window.setTimeout(
      () =>
        setMprisExtras(
          {
            volume,
            rate: effects.speed,
            loopMode,
            shuffle: shuffleOn,
          },
          playbackTime()
        ),
      150
    );
    return () => window.clearTimeout(id);
  }, [volume, effects.speed, loopMode, shuffleOn, playbackTime]);

  useEffect(() => {
    registerDualSenseHandler((action) => {
      if (!pluginManager.isEnabled('dualsense-pad')) return;
      if (action === 'toggle-play') togglePlayRef.current();
      else if (action === 'next') playNextRef.current();
      else if (action === 'prev') playPrevRef.current();
    });
  }, [playNextRef, playPrevRef, togglePlayRef]);

  return { hotkeyActionRef };
}
