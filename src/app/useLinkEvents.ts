import { type RefObject, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import type { SettingsCategory } from '../components/settings/registry';
import type { CastState } from './useCastState';
import type { Controls } from './useControls';
import type { MusicLinks, Recognition } from './useMusicLinks';
import type { PlayerState } from './usePlayerState';

interface LinkEventsDeps {
  links: MusicLinks;
  player: PlayerState;
  castState: CastState;
  controls: Controls;
  hotkeyActionRef: RefObject<((action: string) => void) | null>;
  openSettingsRef: RefObject<(cat?: SettingsCategory, id?: string, focus?: boolean) => void>;
}

export function useLinkEvents({
  links,
  player,
  castState,
  controls,
  hotkeyActionRef,
  openSettingsRef,
}: LinkEventsDeps) {
  const { openReleaseRef, playLinkRef, openPathsRef, recognizedRef } = links;
  const { togglePlayRef, playNextRef, playPrevRef, toggleSaveRef, seekToRef } = controls;
  const { castActiveRef } = castState;
  const { audio } = player;

  useEffect(() => {
    // jedna subskrypcja na życie okna: ponowne listen przy zmianie głośności zdublowałoby akcje
    let disposed = false;
    const offs: (() => void)[] = [];
    const keep = (p: Promise<() => void>) =>
      void p.then((fn) => (disposed ? fn() : offs.push(fn))).catch(() => undefined);
    const tray = listen<string>('zenith-tray-action', (e) => {
      const a = e.payload;
      if (a === 'toggle-play') void togglePlayRef.current();
      else if (a === 'next') playNextRef.current();
      else if (a === 'prev') playPrevRef.current();
      else if (a === 'open-settings') openSettingsRef.current();
      else hotkeyActionRef.current?.(a);
    });
    const mini = listen<string>('zenith-mini-action', (e) => {
      const a = e.payload;
      if (a === 'toggle-play') void togglePlayRef.current();
      else if (a === 'next') playNextRef.current();
      else if (a === 'prev') playPrevRef.current();
      else if (a === 'like') toggleSaveRef.current();
      else if (a.startsWith('seek:')) {
        const t = Number(a.slice(5));
        if (Number.isFinite(t) && t >= 0) seekToRef.current(t);
      } else if (a === 'mute' || a.startsWith('volume:')) hotkeyActionRef.current?.(a);
    });
    const link = listen<string>('zenith-deeplink', (e) => void playLinkRef.current(e.payload));
    const release = listen<string>('zenith-release', (e) => void openReleaseRef.current(e.payload));
    // pliki z Eksploratora, Findera i wiersza poleceń idą tą samą drogą co upuszczone na okno
    const files = listen<string>('zenith-open-files', (e) =>
      openPathsRef.current(JSON.parse(e.payload) as string[])
    );
    const recognized = listen<string>('zenith-recognize', (e) =>
      recognizedRef.current(JSON.parse(e.payload) as Recognition)
    );
    // komputer zasypia: po wybudzeniu muzyka nie rusza sama, a telewizor gra dalej, bo uśpienie go nie dotyczy
    keep(
      listen('zenith-suspend', () => {
        if (!castActiveRef.current) audio.pause();
      })
    );
    keep(tray);
    keep(mini);
    keep(link);
    keep(release);
    keep(files);
    keep(recognized);
    // Rust trzyma akcje z czasu odbudowy okna, dopóki nie wie, że nasłuchy już stoją
    void Promise.all([tray, mini, link, release, files, recognized])
      .then(() => invoke('ui_ready'))
      .catch(() => undefined);
    return () => {
      disposed = true;
      offs.forEach((fn) => fn());
    };
  }, [
    audio,
    castActiveRef,
    togglePlayRef,
    playNextRef,
    playPrevRef,
    toggleSaveRef,
    seekToRef,
    playLinkRef,
    openReleaseRef,
    openPathsRef,
    recognizedRef,
    openSettingsRef,
    hotkeyActionRef,
  ]);

  useEffect(() => {
    const off = getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === 'drop') openPathsRef.current(e.payload.paths);
    });
    return () => void off.then((fn) => fn()).catch(() => undefined);
  }, [openPathsRef]);
}
