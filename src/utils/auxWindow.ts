import { WebviewWindow } from '@tauri-apps/api/webviewWindow';
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { useEffect, useState } from 'react';
import type { MouseEvent as ReactMouseEvent } from 'react';
import type { Strings } from '../i18n';

export const isMac = () => /\bMac/.test(navigator.userAgent);

/** macOS nie daje dostępu do dźwięku innych programów bez osobnego sterownika. */
export const CAN_RECOGNIZE = !isMac();

type AuxTexts = { lang: string; t: Strings };
let texts: AuxTexts;

/** Małe okna nie mają u siebie żadnego języka, więc proszą o napisy przed pierwszym rysowaniem. */
export async function loadAuxTexts(): Promise<AuxTexts> {
  const lang = localStorage.getItem('zenith_lang') || 'en';
  document.documentElement.lang = lang;
  const t = await invoke<Strings>('ui_texts', { lang }).catch(() => ({}) as Strings);
  return (texts = { lang, t });
}

export function useAuxTexts(): AuxTexts {
  const [now, setNow] = useState(texts);
  useEffect(() => {
    const onStorage = (e: StorageEvent) => {
      if (e.key === null || e.key === 'zenith_lang') void loadAuxTexts().then(setNow);
    };
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, []);
  return now;
}

export function startWindowDrag(e: ReactMouseEvent) {
  if (e.button !== 0) return;
  const target = e.target as HTMLElement | null;
  if (target?.closest('button, a, input, select, textarea, [data-no-drag]')) return;
  e.preventDefault();
  void getCurrentWindow().startDragging();
}

export const closeThisWindow = () =>
  invoke('close_window', { label: getCurrentWindow().label }).catch(() => undefined);

/** Zwykłe `emit` jest w małych oknach zamknięte; Rust przepuszcza tylko ich własne zdarzenia. */
export const auxEmit = (event: string, payload?: string) =>
  invoke('aux_emit', { event, payload }).catch(() => undefined);

export function currentWindowLabel(): string {
  try {
    return getCurrentWindow().label;
  } catch {
    return '';
  }
}

export function isLinuxDesktop(ua = navigator.userAgent || ''): boolean {
  return /\bLinux\b/.test(ua) && !/Android/.test(ua);
}

export function markOpaqueAuxWindow() {
  if (!isLinuxDesktop()) return;
  document.documentElement.classList.add('opaque-window');
  document.documentElement.style.background = 'rgb(var(--bg, 10 11 16))';
  if (document.body) document.body.style.background = 'rgb(var(--bg, 10 11 16))';
  const root = document.getElementById('root');
  if (root) root.style.background = 'rgb(var(--bg, 10 11 16))';
}

export const auxWindowExists = (label: string) =>
  WebviewWindow.getByLabel(label).then(Boolean, () => false);
