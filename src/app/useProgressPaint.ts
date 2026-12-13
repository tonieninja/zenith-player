import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { isNativeAudio } from '../audio/engine';
import { useLatest } from '../hooks/useLatest';
import { startupShowRemaining } from '../plugins/rememberSession';
import { formatTime } from '../utils/playback';
import { waveMask, waveSeek as waveSeekFlag } from '../utils/waveform';
import type { PlayerState } from './usePlayerState';

interface ProgressPaintDeps {
  player: PlayerState;
}

export function useProgressPaint({ player }: ProgressPaintDeps) {
  const { durationRef } = player;
  const progressFillRef = useRef<HTMLDivElement>(null);
  const progressHandleRef = useRef<HTMLDivElement>(null);
  const progressTimeElRef = useRef<HTMLSpanElement>(null);
  const durationTimeElRef = useRef<HTMLSpanElement>(null);
  const [showRemaining, setShowRemaining] = useState(startupShowRemaining);
  const showRemainingRef = useLatest(showRemaining);
  const progressScrubRef = useRef(false);

  const paintProgressUi = useCallback(
    (t: number, d = durationRef.current) => {
      const pct = d > 0 ? (t / d) * 100 : 0;
      progressFillRef.current?.style.setProperty('width', `${pct}%`);
      // wartość suwaka idzie tą samą drogą co pasek, bez renderu Reacta przy każdym timeupdate
      const seekTrack = progressFillRef.current?.parentElement;
      // wywołanie co 500 ms, a napisy zmieniają się raz na sekundę albo wcale, więc piszemy tylko różnice
      const setText = (el: Element | null | undefined, text: string) => {
        if (el && el.textContent !== text) el.textContent = text;
      };
      const setAttr = (el: Element | null | undefined, name: string, value: string) => {
        if (el && el.getAttribute(name) !== value) el.setAttribute(name, value);
      };
      seekTrack?.style.setProperty('--progress', `${pct}%`);
      setAttr(seekTrack, 'aria-valuenow', String(Math.round(t)));
      setAttr(seekTrack, 'aria-valuetext', `${formatTime(t)} / ${formatTime(d)}`);
      progressHandleRef.current?.style.setProperty('left', `${pct}%`);
      if (!progressScrubRef.current) setText(progressTimeElRef.current, formatTime(t));
      setText(
        durationTimeElRef.current,
        showRemainingRef.current && d > 0
          ? `-${formatTime(Math.max(0, d - t))}`
          : d > 0
            ? formatTime(d)
            : '0:00'
      );
    },
    [durationRef, showRemainingRef]
  );
  const paintProgressUiRef = useLatest<(t: number, d?: number) => void>(paintProgressUi);

  return {
    progressFillRef,
    progressHandleRef,
    progressTimeElRef,
    durationTimeElRef,
    showRemaining,
    setShowRemaining,
    showRemainingRef,
    progressScrubRef,
    paintProgressUi,
    paintProgressUiRef,
  };
}

export type ProgressUi = ReturnType<typeof useProgressPaint>;

export function useWave({ currentTrack, audioRef }: PlayerState, duration: number) {
  const waveSeek = waveSeekFlag.useValue();
  const [wave, setWave] = useState<string | null>(null);
  useEffect(() => {
    setWave(null);
    // silnik natywny czyta falę ze spoolu decku; w trybie przeglądarki plik pobierałby się drugi raz
    const src = audioRef.current?.src;
    if (!waveSeek || !isNativeAudio() || !src || duration < 5) return;
    let live = true;
    void invoke<number[] | null>('zaudio_waveform', { url: src, d: duration })
      .catch(() => null)
      .then((w) => {
        if (live && w?.length && audioRef.current?.src === src) setWave(waveMask(w));
      });
    return () => {
      live = false;
    };
  }, [waveSeek, currentTrack?.id, duration, audioRef]);
  return wave;
}
