import { useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { isNativeAudio } from '../audio/engine';
import { keepAwake as keepAwakeFlag, syncKeepAwake } from '../utils/keepAwake';
import type { PlayerState } from './usePlayerState';

interface KeepAwakeDeps {
  player: PlayerState;
  cinema: { on: boolean; idle: boolean; setCinema: (next: boolean) => void };
}

export function useKeepAwake({ player, cinema }: KeepAwakeDeps) {
  const isPlaying = player.playing.useValue();
  const keepAwake = keepAwakeFlag.useValue();

  useEffect(() => {
    const on = keepAwake || cinema.on;
    syncKeepAwake(on, isPlaying);
    // blokada znika przy ukrytym oknie, więc po powrocie trzeba o nią poprosić jeszcze raz
    const back = () => syncKeepAwake(on, isPlaying);
    document.addEventListener('visibilitychange', back);
    return () => document.removeEventListener('visibilitychange', back);
  }, [keepAwake, cinema.on, isPlaying]);

  useEffect(() => {
    // natywne wyjście trzyma blokadę uśpienia samo; WebKitGTK na Linuksie jej nie zakłada
    if (!isNativeAudio())
      void invoke('sleep_inhibit_web', { on: isPlaying }).catch(() => undefined);
  }, [isPlaying]);
}
