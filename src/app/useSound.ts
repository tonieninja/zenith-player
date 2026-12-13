import { useEffect } from 'react';
import { monoAudio, nightMode, useBalance } from '../audio/listening';
import { useLatest } from '../hooks/useLatest';
import { bindFx } from '../plugins/equalizer';
import {
  PLAYBACK_SPEEDS,
  setEffects,
  skipSilence,
  trimTails,
  useEffects,
} from '../plugins/playbackSpeed';
import type { PlayerState } from './usePlayerState';

interface SoundDeps {
  player: PlayerState;
  pluginStates: Record<string, boolean>;
}

export function useSound({ player, pluginStates }: SoundDeps) {
  const { audio, volumeRef } = player;

  // pozostałe ścieżki same piszą głośność do silnika; zapis tutaj przerwałby rampę wtyczki płynnej głośności
  useEffect(() => {
    audio.volume = volumeRef.current;
  }, [audio, volumeRef]);

  // tempo z MPRIS trafia na najbliższy stopień z okienka efektów
  const applyRateRef = useLatest((v: number) => {
    if (!Number.isFinite(v) || v <= 0) return;
    const speed = PLAYBACK_SPEEDS.reduce((a, b) => (Math.abs(b - v) < Math.abs(a - v) ? b : a));
    setEffects({ speed });
  });

  const effects = useEffects();
  const skipSilenceOn = skipSilence.useValue();
  const trimTailsOn = trimTails.useValue();
  const night = nightMode.useValue();
  const mono = monoAudio.useValue();
  const balance = useBalance();
  useEffect(() => {
    audio.playbackRate = effects.speed;
    audio.setPitch(effects.pitch);
    audio.setReverb(effects.reverb);
    audio.setSkipSilence(skipSilenceOn);
    audio.setTrimTails(trimTailsOn);
  }, [audio, effects, skipSilenceOn, trimTailsOn]);
  useEffect(() => {
    audio.setListening(night, mono, balance / 100);
  }, [audio, night, mono, balance]);

  useEffect(() => {
    bindFx(
      audio,
      Boolean(pluginStates['equalizer']),
      Boolean(pluginStates['loudness-normalization'])
    );
  }, [audio, pluginStates]);

  return { applyRateRef, effects };
}

export type Sound = ReturnType<typeof useSound>;
